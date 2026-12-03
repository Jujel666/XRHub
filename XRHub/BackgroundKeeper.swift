import AVFoundation
import Foundation

/// Тримає застосунок «живим» на заблокованому екрані: безперервно програє тишу
/// (UIBackgroundModes = audio). Так iOS не заморожує Telegram-бот, сповіщення про світло і опитування.
@MainActor
final class BackgroundKeeper {
    static let shared = BackgroundKeeper()
    private var player: AVAudioPlayer?
    private(set) var running = false

    func start() {
        let session = AVAudioSession.sharedInstance()
        try? session.setCategory(.playback, options: [.mixWithOthers])
        try? session.setActive(true)
        if player == nil, let p = try? AVAudioPlayer(data: Self.silentWAV(seconds: 2)) {
            p.numberOfLoops = -1
            p.volume = 0.01
            player = p
        }
        running = player?.play() ?? false
        observeOnce()
    }

    private var observing = false
    private func observeOnce() {
        guard !observing else { return }
        observing = true
        let nc = NotificationCenter.default
        // дзвінок, Siri, будильник перериває звук — після них запускаємось знову
        nc.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { [weak self] note in
            let type = (note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init)
            if type == .ended { Task { @MainActor in self?.start() } }
        }
        nc.addObserver(forName: AVAudioSession.mediaServicesWereResetNotification, object: nil, queue: .main) { [weak self] _ in
            Task { @MainActor in self?.player = nil; self?.start() }
        }
        nc.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: .main) { [weak self] _ in
            Task { @MainActor in if self?.player?.isPlaying == false { self?.start() } }
        }
    }

    /// 8 кГц, 16 біт, моно, суцільні нулі.
    private static func silentWAV(seconds: Int) -> Data {
        let rate: UInt32 = 8000
        let samples = Int(rate) * seconds
        let dataBytes = UInt32(samples * 2)
        var d = Data()
        func u32(_ v: UInt32) { var x = v.littleEndian; d.append(Data(bytes: &x, count: 4)) }
        func u16(_ v: UInt16) { var x = v.littleEndian; d.append(Data(bytes: &x, count: 2)) }
        d.append("RIFF".data(using: .ascii)!); u32(36 + dataBytes)
        d.append("WAVE".data(using: .ascii)!)
        d.append("fmt ".data(using: .ascii)!); u32(16); u16(1); u16(1); u32(rate); u32(rate * 2); u16(2); u16(16)
        d.append("data".data(using: .ascii)!); u32(dataBytes)
        d.append(Data(count: Int(dataBytes)))
        return d
    }
}
