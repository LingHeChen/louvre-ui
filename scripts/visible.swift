// Only query windows for the smoke-test process. No screen capture.
import CoreGraphics
import Foundation

guard (2...3).contains(CommandLine.arguments.count),
      let pid = Int32(CommandLine.arguments[1]) else { exit(2) }
let minimum = CommandLine.arguments.count == 3 ? Int(CommandLine.arguments[2]) ?? 1 : 1
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements],
                                      kCGNullWindowID) as? [[String: Any]] ?? []
let visible = list.filter { window in
    guard window[kCGWindowOwnerPID as String] as? Int32 == pid,
          window[kCGWindowLayer as String] as? Int == 0,
          let bounds = window[kCGWindowBounds as String] as? [String: Any],
          let width = bounds["Width"] as? Double, let height = bounds["Height"] as? Double
    else { return false }
    return width > 100 && height > 100
}
exit(visible.count >= minimum ? 0 : 1)
