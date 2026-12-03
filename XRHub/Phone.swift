import AVFoundation
import AudioToolbox
import Foundation
import UIKit

/// Можливості самого XR, доступні звичайному застосунку на передньому плані.
@MainActor
final class Phone: NSObject {
    private let speech = AVSpeechSynthesizer()
    private let camera = Camera()

    // MARK: Камера

    func photo(front: Bool) async throws -> Data {
        try await camera.snap(front: front)
    }

    // MARK: Ліхтарик

    func torch(_ on: Bool) throws {
        guard let dev = AVCaptureDevice.default(for: .video), dev.hasTorch else { throw HubError.bad("ліхтарика немає") }
        try dev.lockForConfiguration()
        defer { dev.unlockForConfiguration() }
        if on { try dev.setTorchModeOn(level: AVCaptureDevice.maxAvailableTorchLevel) } else { dev.torchMode = .off }
    }

    var torchIsOn: Bool { AVCaptureDevice.default(for: .video)?.torchMode == .on }

    // MARK: Голос

    func say(_ text: String) {
        try? AVAudioSession.sharedInstance().setCategory(.playback, options: [.mixWithOthers])
        try? AVAudioSession.sharedInstance().setActive(true)
        let u = AVSpeechUtterance(string: text)
        u.voice = AVSpeechSynthesisVoice(language: "uk-UA") ?? AVSpeechSynthesisVoice(language: "ru-RU")
        u.rate = 0.48
        u.volume = 1.0
        speech.speak(u)
    }

    /// «Знайти телефон»: вібрація + голос кілька разів.
    func ring() {
        for i in 0..<5 {
            DispatchQueue.main.asyncAfter(deadline: .now() + Double(i) * 2.0) {
                AudioServicesPlayAlertSound(SystemSoundID(kSystemSoundID_Vibrate))
                AudioServicesPlaySystemSound(1005)
            }
        }
        say("Я тут. Я тут. Я тут.")
    }

    // MARK: Інформація

    var infoText: String {
        let d = UIDevice.current
        let level = d.batteryLevel < 0 ? "?" : "\(Int(d.batteryLevel * 100))%"
        let state: String
        switch d.batteryState {
        case .charging: state = "заряджається"
        case .full: state = "повний, на зарядці"
        case .unplugged: state = "на батареї"
        default: state = "?"
        }
        let up = fmtDuration(ProcessInfo.processInfo.systemUptime)
        var lines = [
            "📱 <b>\(d.name)</b> · iOS \(d.systemVersion)",
            "🔋 \(level), \(state)",
            "⏱ Працює без перезавантаження: \(up)",
        ]
        if let free = freeSpace { lines.append("💾 Вільно: \(free)") }
        if let ip = Phone.localIP { lines.append("🌐 IP: \(ip)") }
        lines.append("🔦 Ліхтарик: \(torchIsOn ? "увімкнений" : "вимкнений")")
        return lines.joined(separator: "\n")
    }

    private var freeSpace: String? {
        guard let v = try? URL(fileURLWithPath: NSHomeDirectory())
            .resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey]).volumeAvailableCapacityForImportantUsage
        else { return nil }
        return ByteCountFormatter.string(fromByteCount: v, countStyle: .file)
    }

    static var localIP: String? {
        var addr: String?
        var ifaddr: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&ifaddr) == 0, let first = ifaddr else { return nil }
        defer { freeifaddrs(ifaddr) }
        for ptr in sequence(first: first, next: { $0.pointee.ifa_next }) {
            let ifa = ptr.pointee
            guard ifa.ifa_addr.pointee.sa_family == UInt8(AF_INET), String(cString: ifa.ifa_name) == "en0" else { continue }
            var host = [CChar](repeating: 0, count: Int(NI_MAXHOST))
            getnameinfo(ifa.ifa_addr, socklen_t(ifa.ifa_addr.pointee.sa_len), &host, socklen_t(host.count), nil, 0, NI_NUMERICHOST)
            addr = String(cString: host)
        }
        return addr
    }
}

/// Знімок без превʼю: сесія запускається на мить і зупиняється.
final class Camera: NSObject, AVCapturePhotoCaptureDelegate, @unchecked Sendable {
    private var cont: CheckedContinuation<Data, Error>?
    private var session: AVCaptureSession?
    private let queue = DispatchQueue(label: "xrhub.camera")

    func snap(front: Bool) async throws -> Data {
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: break
        case .notDetermined:
            guard await AVCaptureDevice.requestAccess(for: .video) else { throw HubError.bad("немає доступу до камери") }
        default:
            throw HubError.bad("доступ до камери заборонено в Параметрах")
        }
        guard cont == nil else { throw HubError.bad("камера зайнята") }

        let session = AVCaptureSession()
        session.sessionPreset = .photo
        guard let dev = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: front ? .front : .back),
              let input = try? AVCaptureDeviceInput(device: dev), session.canAddInput(input) else {
            throw HubError.bad("камера недоступна")
        }
        session.addInput(input)
        let output = AVCapturePhotoOutput()
        guard session.canAddOutput(output) else { throw HubError.bad("камера недоступна") }
        session.addOutput(output)
        self.session = session

        await withCheckedContinuation { (c: CheckedContinuation<Void, Never>) in
            queue.async { session.startRunning(); c.resume() }
        }
        try await Task.sleep(nanoseconds: 1_500_000_000)   // автоекспозиція і фокус

        return try await withCheckedThrowingContinuation { c in
            self.cont = c
            let settings = AVCapturePhotoSettings(format: [AVVideoCodecKey: AVVideoCodecType.jpeg])
            output.capturePhoto(with: settings, delegate: self)
            queue.asyncAfter(deadline: .now() + 10) { [weak self] in
                self?.finish(.failure(HubError.timeout))
            }
        }
    }

    func photoOutput(_ output: AVCapturePhotoOutput, didFinishProcessingPhoto photo: AVCapturePhoto, error: Error?) {
        if let data = photo.fileDataRepresentation() { finish(.success(data)) }
        else { finish(.failure(error ?? HubError.bad("фото не вийшло"))) }
    }

    private func finish(_ result: Result<Data, Error>) {
        queue.async {
            guard let c = self.cont else { return }
            self.cont = nil
            self.session?.stopRunning()
            self.session = nil
            c.resume(with: result)
        }
    }
}
