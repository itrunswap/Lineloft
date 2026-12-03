// Exercise the packaged app on the runner's WindowServer, including a normal exit.
import AppKit
import CoreGraphics
import Foundation

enum SmokeError: Error { case noWindow, failedToQuit, invalidArguments, invalidBuiltInKeymap }

func run() throws {
    guard CommandLine.arguments.count == 2 else { throw SmokeError.invalidArguments }
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: directory) }
    let file = directory.appendingPathComponent("welcome.txt")
    try "Lineloft native release smoke".write(to: file, atomically: true, encoding: .utf8)
    let process = Process()
    process.executableURL = URL(fileURLWithPath: CommandLine.arguments[1])
    let profile = directory.appendingPathComponent("profile")
    process.arguments = ["--user-data-dir", profile.path, file.path]
    try process.run()
    defer { if process.isRunning { process.terminate() } }
    let start = Date()
    var windowSize: CGSize?
    while process.isRunning && Date().timeIntervalSince(start) < 90 {
        let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements],
                                                  kCGNullWindowID) as? [[String: Any]] ?? []
        for window in windows where window[kCGWindowOwnerPID as String] as? Int32 == process.processIdentifier {
            guard let bounds = window[kCGWindowBounds as String] as? [String: Any],
                  let width = bounds["Width"] as? Double, let height = bounds["Height"] as? Double,
                  width >= 450, height >= 300 else { continue }
            windowSize = CGSize(width: width, height: height)
            break
        }
        if windowSize != nil { break }
        Thread.sleep(forTimeInterval: 0.25)
    }
    guard let size = windowSize else { throw SmokeError.noWindow }
    print("Visible Lineloft window \(size) after \(Date().timeIntervalSince(start)) s")
    guard let app = NSRunningApplication(processIdentifier: process.processIdentifier),
          app.terminate() else { throw SmokeError.failedToQuit }
    let end = Date().addingTimeInterval(20)
    while process.isRunning && Date() < end { Thread.sleep(forTimeInterval: 0.25) }
    guard !process.isRunning && process.terminationStatus == 0 else { throw SmokeError.failedToQuit }
    let log = try String(contentsOf: profile.appendingPathComponent("logs/Lineloft.log"), encoding: .utf8)
    guard !log.contains("Error loading built-in keymap"),
          !log.contains("JSON parse error in built-in keymap") else { throw SmokeError.invalidBuiltInKeymap }
}

try run()
