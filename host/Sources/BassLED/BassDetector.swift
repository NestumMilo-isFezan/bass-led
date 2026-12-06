import Accelerate
import Foundation

/// One analysis step, about every 10 ms.
struct Frame {
    var level: UInt8   // 0-255, bass amount relative to the recent peak
    var hit: Bool      // true when a bass hit (kick) starts
}

/// Finds bass hits in a mono audio stream.
///
/// Every `hop` samples it takes the last `windowSize` samples, measures the
/// energy between `lowHz` and `highHz` (a DFT at those frequencies only), and
/// compares it to the average of the last second. A jump above
/// `sensitivity * average` is a hit.
final class BassDetector {
    let sampleRate: Double
    let windowSize = 1024
    let hop = 256

    private var ring: [Float]
    private var ringPos = 0
    private var sinceHop = 0
    private let window: [Float]
    private let windowGain: Float

    private var bandLow = -1.0
    private var bandHigh = -1.0
    private var cosTables: [[Float]] = []
    private var sinTables: [[Float]] = []

    private var history: [Float]
    private var historyPos = 0
    private var historyFilled = 0
    private var peak: Float = 1e-6
    private var slowPeak: Float = 1e-6
    private var previous: Float = 0
    private var samplesSinceHit = Int.max / 2

    /// Below this the music is treated as silence (no hits).
    private let noiseFloor: Float = 1e-4

    init(sampleRate: Double) {
        self.sampleRate = sampleRate
        ring = [Float](repeating: 0, count: windowSize)
        window = vDSP.window(ofType: Float.self, usingSequence: .hanningDenormalized,
                             count: windowSize, isHalfWindow: false)
        windowGain = window.reduce(0, +)
        let hopsPerSecond = Int(sampleRate) / hop
        history = [Float](repeating: 0, count: max(hopsPerSecond, 8))
    }

    /// Feed new samples; returns one Frame per completed hop.
    func process(_ samples: [Float], settings s: Settings) -> [Frame] {
        if s.lowHz != bandLow || s.highHz != bandHigh {
            buildTables(low: s.lowHz, high: s.highHz)
        }
        var frames: [Frame] = []
        for x in samples {
            ring[ringPos] = x
            ringPos = (ringPos + 1) % windowSize
            sinceHop += 1
            samplesSinceHit += 1
            if sinceHop == hop {
                sinceHop = 0
                frames.append(analyse(s))
            }
        }
        return frames
    }

    private func buildTables(low: Double, high: Double) {
        bandLow = low
        bandHigh = high
        cosTables.removeAll()
        sinTables.removeAll()
        // One probe every 10 Hz across the band.
        var f = low
        while f <= high {
            let w = 2 * Double.pi * f / sampleRate
            var c = [Float](repeating: 0, count: windowSize)
            var sn = [Float](repeating: 0, count: windowSize)
            for n in 0..<windowSize {
                c[n] = Float(cos(w * Double(n))) * window[n]
                sn[n] = Float(sin(w * Double(n))) * window[n]
            }
            cosTables.append(c)
            sinTables.append(sn)
            f += 10
        }
    }

    private func analyse(_ s: Settings) -> Frame {
        // Unroll the ring so the oldest sample is first.
        let frame = Array(ring[ringPos...] + ring[..<ringPos])

        var energy: Float = 0
        for k in 0..<cosTables.count {
            let re = vDSP.dot(frame, cosTables[k])
            let im = vDSP.dot(frame, sinTables[k])
            let amp = 2 * sqrt(re * re + im * im) / windowGain
            energy += amp * amp
        }
        energy /= Float(max(cosTables.count, 1))

        // Mean and spread of the last second.
        let past = history.prefix(historyFilled)
        let average = historyFilled > 0 ? past.reduce(0, +) / Float(historyFilled) : energy
        let spread = historyFilled > 0
            ? sqrt(past.reduce(0) { $0 + ($1 - average) * ($1 - average) } / Float(historyFilled))
            : 0
        history[historyPos] = energy
        historyPos = (historyPos + 1) % history.count
        historyFilled = min(historyFilled + 1, history.count)

        // Slowly falling peaks: a fast one for the glow level, a slow one (~10 s)
        // that remembers how strong this song's kicks are.
        peak = max(energy, peak * 0.995, 1e-6)
        slowPeak = max(energy, slowPeak * 0.999, 1e-6)
        let level = UInt8(min(255, (sqrt(energy / peak) * 255).rounded()))

        // A hit must be: above silence, a jump over the recent average,
        // clearly outside normal wobble, rising, and a real share of this
        // song's strongest bass. The last two stop steady noise from flickering.
        let cooldownSamples = Int(s.cooldownMs / 1000 * sampleRate)
        let hit = energy > noiseFloor
            && energy > Float(s.sensitivity) * average
            && energy > average + 2.5 * spread
            && energy > previous
            && energy > 0.2 * slowPeak
            && samplesSinceHit >= cooldownSamples
        previous = energy
        if hit { samplesSinceHit = 0 }

        return Frame(level: energy > noiseFloor ? level : 0, hit: hit)
    }
}
