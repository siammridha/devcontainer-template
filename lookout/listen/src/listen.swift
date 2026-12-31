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
    private let sound = AsyncStream.makeStream(of: AVAudioPCMBuffer.self)
    private var recording: [AVAudioPCMBuffer] = []
    private var unread: AVAudioFrameCount = 0
    private var engine: AVAudioEngine?
    private var recorder: Task<Void, Never>?
    private var reading: Task<Void, Never>?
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
            engine = try record(to: sound.continuation) { [weak self] in
                self?.report(listening, "")
            }
            recorder = Task { [weak self, stream = sound.stream] in
                for await buffer in stream { self?.add(buffer) }
            }
        } catch {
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
        reading?.cancel()
        Task {
            await recorder?.value
            let result: (Int32, String)
            do {
                result = (heard, try await words(in: recording))
            } catch {
                result = (failed, error.localizedDescription)
            }
            send(result.0, result.1)
        }
    }

    private func add(_ buffer: AVAudioPCMBuffer) {
        recording.append(buffer)
        unread += buffer.frameLength
        guard held, reading == nil, unread >= AVAudioFrameCount(soundFormat.sampleRate / 2) else { return }
        unread = 0
        reading = Task { [weak self, recording] in
            do {
                self?.report(soFar, try await words(in: recording))
            } catch {
                self?.report(soFar, "No live words: \(error.localizedDescription)")
            }
            self?.reading = nil
        }
    }

    private func report(_ kind: Int32, _ text: String) {
        if held { send(kind, text) }
    }
}

// The microphone's own format would take about ten times the memory.
let soundFormat = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16000, channels: 1, interleaved: true)!

func speechAllowed() async -> Bool {
    await withCheckedContinuation { done in
        SFSpeechRecognizer.requestAuthorization { done.resume(returning: $0 == .authorized) }
    }
}

// Not in the class: the tap runs on the audio thread, and a main-actor closure may not.
func record(
    to stream: AsyncStream<AVAudioPCMBuffer>.Continuation, firstSound: @escaping @MainActor () -> Void
) throws -> AVAudioEngine {
    let engine = AVAudioEngine()
    let format = engine.inputNode.outputFormat(forBus: 0)
    guard format.sampleRate > 0 else { throw Failure("No microphone was found.") }
    guard let converter = makeConverter(from: format, to: soundFormat) else {
        throw Failure("The microphone's sound could not be converted.")
    }
    var first = true
    engine.inputNode.installTap(onBus: 0, bufferSize: 1024, format: format) { buffer, _ in
        if first {
            first = false
            DispatchQueue.main.async { firstSound() }
        }
        guard let sound = try? converted(buffer, with: converter) else { return }
        stream.yield(sound)
    }
    engine.prepare()
    try engine.start()
    return engine
}

func speechTranscriber() async throws -> SpeechTranscriber {
    guard let locale = await SpeechTranscriber.supportedLocale(equivalentTo: Locale.current) else {
        throw Failure("Apple's speech recognition does not support this Mac's language.")
    }
    let transcriber = SpeechTranscriber(locale: locale, preset: .transcription)
    if let request = try await AssetInventory.assetInstallationRequest(supporting: [transcriber]) {
        try await request.downloadAndInstall()
    }
    return transcriber
}

func feed(_ sound: [AVAudioPCMBuffer], to analyzer: SpeechAnalyzer, for transcriber: SpeechTranscriber) async throws {
    guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [transcriber]) else {
        throw Failure("Apple's speech recognition gave no sound format.")
    }
    let input = AsyncStream.makeStream(of: AnalyzerInput.self)
    defer { input.continuation.finish() }
    try await analyzer.start(inputSequence: input.stream)
    guard let converter = makeConverter(from: soundFormat, to: format) else {
        throw Failure("The microphone's sound could not be converted.")
    }
    for buffer in sound {
        input.continuation.yield(AnalyzerInput(buffer: try converted(buffer, with: converter)))
    }
}

func makeConverter(from: AVAudioFormat, to: AVAudioFormat) -> AVAudioConverter? {
    let converter = AVAudioConverter(from: from, to: to)
    // Otherwise the converter holds back sound to smooth the start.
    converter?.primeMethod = .none
    return converter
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

func words(in recording: [AVAudioPCMBuffer]) async throws -> String {
    guard !recording.isEmpty else { return "" }
    let transcriber = try await speechTranscriber()
    let analyzer = SpeechAnalyzer(modules: [transcriber])
    return try await withTaskCancellationHandler {
        async let text = transcriber.results.reduce(into: "") { $0 += String($1.text.characters) + " " }
        try await feed(recording, to: analyzer, for: transcriber)
        try await analyzer.finalizeAndFinishThroughEndOfInput()
        return oneSpaced(try await text)
    } onCancel: {
        Task { await analyzer.cancelAndFinishNow() }
    }
}
