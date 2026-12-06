import CoreServices
import Foundation

enum Clock {
    nonisolated(unsafe) static var start = 0.0
}

let args = CommandLine.arguments
guard args.count >= 3 else {
    print("usage: fsevents-watch.swift <dir> <command> [args...]")
    exit(2)
}

let callback: FSEventStreamCallback = { _, _, _, _, _, _ in
    guard Clock.start > 0 else { return }
    print(String(format: "event after %.2f s", Date().timeIntervalSince1970 - Clock.start))
    exit(0)
}

var context = FSEventStreamContext()
guard let stream = FSEventStreamCreate(
    nil, callback, &context, [args[1]] as CFArray,
    FSEventStreamEventId(kFSEventStreamEventIdSinceNow), 0,
    FSEventStreamCreateFlags(kFSEventStreamCreateFlagFileEvents | kFSEventStreamCreateFlagNoDefer)
) else {
    print("could not watch \(args[1])")
    exit(2)
}
FSEventStreamSetDispatchQueue(stream, DispatchQueue.main)
FSEventStreamStart(stream)

DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
    let process = Process()
    process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
    process.arguments = Array(args[2...])
    Clock.start = Date().timeIntervalSince1970
    do {
        try process.run()
    } catch {
        print("could not run command: \(error)")
        exit(2)
    }
}
DispatchQueue.main.asyncAfter(deadline: .now() + 10.5) {
    print("no event within 10 s")
    exit(1)
}
dispatchMain()
