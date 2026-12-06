import CoreMedia
import Foundation
import ScreenCaptureKit

/// Captures everything the Mac plays (Apple Music, Spotify, browser, ...)
/// with ScreenCaptureKit, as mono Float32 samples.
///
/// Needs "Screen & System Audio Recording" permission for the app that runs
/// this tool (for example Terminal).
final class AudioCapture: NSObject, SCStreamOutput, SCStreamDelegate {
    let sampleRate: Int
    private let onSamples: ([Float]) -> Void
    private let queue = DispatchQueue(label: "bass-led.audio", qos: .userInteractive)
    private var stream: SCStream?

    init(sampleRate: Int, onSamples: @escaping ([Float]) -> Void) {
        self.sampleRate = sampleRate
        self.onSamples = onSamples
    }

    func start() async throws {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        guard let display = content.displays.first else { throw CaptureError.noDisplay }

        // Audio is captured system-wide; the display is only required by the API.
        let filter = SCContentFilter(display: display, excludingApplications: [], exceptingWindows: [])

        let config = SCStreamConfiguration()
        config.capturesAudio = true
        config.sampleRate = sampleRate
        config.channelCount = 1
        config.excludesCurrentProcessAudio = true
        // Keep the (unused) video as cheap as possible.
        config.width = 2
        config.height = 2
        config.minimumFrameInterval = CMTime(value: 1, timescale: 1)

        let stream = SCStream(filter: filter, configuration: config, delegate: self)
        try stream.addStreamOutput(self, type: .audio, sampleHandlerQueue: queue)
        // A screen output too, so frames are dropped quietly instead of logged.
        try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
        try await stream.startCapture()
        self.stream = stream
    }

    func stop() async {
        try? await stream?.stopCapture()
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer,
                of type: SCStreamOutputType) {
        guard type == .audio, sampleBuffer.isValid else { return }

        if let desc = sampleBuffer.formatDescription,
           let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(desc)?.pointee,
           asbd.mFormatFlags & kAudioFormatFlagIsFloat == 0 || asbd.mBitsPerChannel != 32 {
            return // only Float32 is handled
        }

        var blockBuffer: CMBlockBuffer?
        var list = AudioBufferList()
        let status = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
            sampleBuffer,
            bufferListSizeNeededOut: nil,
            bufferListOut: &list,
            bufferListSize: MemoryLayout<AudioBufferList>.size,
            blockBufferAllocator: nil,
            blockBufferMemoryAllocator: nil,
            flags: 0,
            blockBufferOut: &blockBuffer
        )
        guard status == noErr, let data = list.mBuffers.mData else { return }

        let count = Int(list.mBuffers.mDataByteSize) / MemoryLayout<Float>.size
        let samples = Array(UnsafeBufferPointer(start: data.assumingMemoryBound(to: Float.self), count: count))
        onSamples(samples)
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        FileHandle.standardError.write(Data("\nbass-led: capture stopped: \(error.localizedDescription)\n".utf8))
        exit(1)
    }
}

enum CaptureError: Error, CustomStringConvertible {
    case noDisplay

    var description: String {
        "no display found (ScreenCaptureKit needs one, even for audio)"
    }
}
