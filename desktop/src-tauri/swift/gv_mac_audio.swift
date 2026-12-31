import Foundation
import ScreenCaptureKit
import CoreMedia

@available(macOS 13.0, *)
final class SystemAudioCollector: NSObject, SCStreamOutput, SCStreamDelegate, @unchecked Sendable {
    var stream: SCStream?

    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .audio else { return }
        guard CMSampleBufferDataIsReady(sampleBuffer),
              let blockBuffer = CMSampleBufferGetDataBuffer(sampleBuffer) else { return }
        let length = CMBlockBufferGetDataLength(blockBuffer)
        guard length > 0 else { return }
        var data = Data(count: length)
        let status = data.withUnsafeMutableBytes { rawBuf -> OSStatus in
            guard let base = rawBuf.baseAddress else { return -1 }
            return CMBlockBufferCopyDataBytes(blockBuffer, atOffset: 0, dataLength: length, destination: base)
        }
        if status == kCMBlockBufferNoErr {
            FileHandle.standardOutput.write(data)
        }
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        fputs("SCStream stopped: \(error.localizedDescription)\n", stderr)
        exit(1)
    }
}

if #available(macOS 13.0, *) {
    let collector = SystemAudioCollector()
    Task {
        do {
            let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
            guard let display = content.displays.first else {
                fputs("No display available for system audio capture\n", stderr)
                exit(1)
            }
            let filter = SCContentFilter(display: display, excludingWindows: [])
            let config = SCStreamConfiguration()
            config.capturesAudio = true
            config.excludesCurrentProcessAudio = true
            config.sampleRate = 16000
            config.channelCount = 1
            config.width = 2
            config.height = 2
            config.minimumFrameInterval = CMTime(value: 1, timescale: 1)

            let stream = SCStream(filter: filter, configuration: config, delegate: collector)
            let queue = DispatchQueue(label: "com.irjavad.greenvoice.sysaudio")
            try stream.addStreamOutput(collector, type: .audio, sampleHandlerQueue: queue)
            try await stream.startCapture()
            collector.stream = stream
        } catch {
            fputs("ScreenCaptureKit error: \(error.localizedDescription)\n", stderr)
            exit(1)
        }
    }
    dispatchMain()
} else {
    fputs("macOS 13.0 or newer is required for native system audio capture\n", stderr)
    exit(2)
}