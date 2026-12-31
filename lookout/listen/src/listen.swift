import AVFoundation
import Speech

typealias Callback = @convention(c) (UnsafeMutableRawPointer, Int32, UnsafePointer<CChar>) -> Void

// The same numbers are in listener.rs.
let listening: Int32 = 0
let soFar: Int32 = 1
let heard: Int32 = 2
let failed: Int32 = 3

struct Failure: LocalizedError {
    let errorDescription: String?
    init(_ text: String) { errorDescription = text }
}

@_cdecl("lookout_listen_start")
func start(_ context: UnsafeMutableRawPointer, _ callback: @escaping Callback) -> UnsafeMutableRawPointer {
    MainActor.assumeIsolated {
        let listener = Listener { kind, text in callback(context, kind, text) }
        Task { await listener.start() }
        return Unmanaged.passRetained(listener).toOpaque()
    }
}

@_cdecl("lookout_listen_finish")
func finish(_ listener: UnsafeMutableRawPointer) {
    MainActor.assumeIsolated {
        Unmanaged<Listener>.fromOpaque(listener).takeRetainedValue().finish()
    }
}

// Rust frees the callback after heard or failed, so exactly one of them is sent, and it is sent last.
@MainActor
final class Listener {
    private let send: (Int32, String) -> Void
    private let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    private let sound = AsyncStream.makeStream(of: AVAudioPCMBuffer.self)
    private var engine: AVAudioEngine?
    private var live: Task<Void, Never>?
    private var held = true

    init(send: @escaping (Int32, String) -> Void) {
        self.send = send
    }

    func start() async {
        do {
            guard await AVCaptureDevice.requestAccess(for: .audio) else {
                throw Failure("Turn on Lookout in System Settings > Privacy & Security > Microphone.")
            }
            guard await speechAllowed() else {
                throw Failure("Turn on Lookout in System Settings > Privacy & Security > Speech Recognition.")
            }
            guard held else { return send(heard, "") }
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            engine = try record(to: recording, sound: sound.continuation) { [weak self] in
                self?.report(listening, "")
            }
            live = Task { [weak self, stream = sound.stream] in
                do {
                    try await liveWords(in: stream) { self?.report(soFar, $0) }
                } catch {
                    self?.report(soFar, "No live words: \(error.localizedDescription)")
                }
            }
        } catch {
            try? FileManager.default.removeItem(at: folder)
            send(failed, error.localizedDescription)
        }
    }

    func finish() {
        held = false
        guard let engine else { return }
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
        self.engine = nil
        sound.continuation.finish()
        Task {
            await live?.value
            let result: (Int32, String)
            do {
                result = (heard, try await words(in: recording))
            } catch {
                result = (failed, error.localizedDescription)
            }
            try? FileManager.default.removeItem(at: folder)
            send(result.0, result.1)
        }
    }

    private func report(_ kind: Int32, _ text: String) {
        if held { send(kind, text) }
    }

    private var recording: URL { folder.appendingPathComponent("recording.caf") }
}

func speechAllowed() async -> Bool {
    await withCheckedContinuation { done in
        SFSpeechRecognizer.requestAuthorization { done.resume(returning: $0 == .authorized) }
    }
}

// Not in the class: the tap runs on the audio thread, and a main-actor closure may not.
func record(
    to url: URL, sound: AsyncStream<AVAudioPCMBuffer>.Continuation, firstSound: @escaping @MainActor () -> Void
) throws -> AVAudioEngine {
    let engine = AVAudioEngine()
    let format = engine.inputNode.outputFormat(forBus: 0)
    guard format.sampleRate > 0 else { throw Failure("No microphone was found.") }
    let file = try AVAudioFile(forWriting: url, settings: format.settings)
    var first = true
    engine.inputNode.installTap(onBus: 0, bufferSize: 1024, format: format) { buffer, _ in
        if first {
            first = false
            DispatchQueue.main.async { firstSound() }
        }
        try? file.write(from: buffer)
        sound.yield(buffer)
    }
    engine.prepare()
    try engine.start()
    return engine
}

func speechTranscriber(_ preset: SpeechTranscriber.Preset) async throws -> SpeechTranscriber {
    guard let locale = await SpeechTranscriber.supportedLocale(equivalentTo: Locale.current) else {
        throw Failure("Apple's speech recognition does not support this Mac's language.")
    }
    let transcriber = SpeechTranscriber(locale: locale, preset: preset)
    if let request = try await AssetInventory.assetInstallationRequest(supporting: [transcriber]) {
        try await request.downloadAndInstall()
    }
    return transcriber
}

func liveWords(in sound: AsyncStream<AVAudioPCMBuffer>, update: @escaping @MainActor (String) -> Void) async throws {
    let transcriber = try await speechTranscriber(.progressiveTranscription)
    guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [transcriber]) else {
        throw Failure("Apple's speech recognition gave no sound format.")
    }
    let reading = Task {
        var settled = ""
        for try await result in transcriber.results {
            let text = settled + String(result.text.characters)
            if result.isFinal { settled = text + " " }
            await update(oneSpaced(text))
        }
    }
    let input = AsyncStream.makeStream(of: AnalyzerInput.self)
    let analyzer = SpeechAnalyzer(modules: [transcriber])
    try await analyzer.start(inputSequence: input.stream)
    var converter: AVAudioConverter?
    for await buffer in sound {
        if converter == nil {
            converter = AVAudioConverter(from: buffer.format, to: format)
            // Otherwise the converter holds back sound to smooth the start.
            converter?.primeMethod = .none
        }
        guard let converter else { throw Failure("The microphone's sound could not be converted.") }
        input.continuation.yield(AnalyzerInput(buffer: try converted(buffer, with: converter)))
    }
    input.continuation.finish()
    // The final text comes from the whole recording, so what is left here is dropped.
    reading.cancel()
    await analyzer.cancelAndFinishNow()
}

func converted(_ buffer: AVAudioPCMBuffer, with converter: AVAudioConverter) throws -> AVAudioPCMBuffer {
    let ratio = converter.outputFormat.sampleRate / converter.inputFormat.sampleRate
    let frames = AVAudioFrameCount((Double(buffer.frameLength) * ratio).rounded(.up)) + 1
    guard let output = AVAudioPCMBuffer(pcmFormat: converter.outputFormat, frameCapacity: frames) else {
        throw Failure("The microphone's sound could not be converted.")
    }
    var given = false
    var problem: NSError?
    converter.convert(to: output, error: &problem) { _, status in
        status.pointee = given ? .noDataNow : .haveData
        defer { given = true }
        return given ? nil : buffer
    }
    if let problem { throw problem }
    return output
}

func oneSpaced(_ text: String) -> String {
    text.split(whereSeparator: \.isWhitespace).joined(separator: " ")
}

func words(in recording: URL) async throws -> String {
    guard try AVAudioFile(forReading: recording).length > 0 else { return "" }
    let wav = recording.deletingPathExtension().appendingPathExtension("wav")
    try convert(recording, to: wav)
    let transcriber = try await speechTranscriber(.transcription)
    let reading = Task {
        var text = ""
        for try await result in transcriber.results { text += String(result.text.characters) + " " }
        return text
    }
    let analyzer = SpeechAnalyzer(modules: [transcriber])
    if let last = try await analyzer.analyzeSequence(from: AVAudioFile(forReading: wav)) {
        try await analyzer.finalizeAndFinish(through: last)
    } else {
        await analyzer.cancelAndFinishNow()
    }
    return oneSpaced(try await reading.value)
}

func convert(_ recording: URL, to wav: URL) throws {
    let process = Process()
    process.executableURL = URL(fileURLWithPath: "/usr/bin/afconvert")
    process.arguments = ["-f", "WAVE", "-d", "LEI16@16000", "-c", "1", recording.path, wav.path]
    try process.run()
    process.waitUntilExit()
    guard process.terminationStatus == 0 else { throw Failure("The recording could not be read.") }
}
