// macOS's own speech recognizer, which writes along while someone talks. Apple offers it to Swift only; everything else is in src/second.rs.
// In: a kind (1 byte), a length (4 bytes, little end first), then that many bytes. Out: one line of JSON each time.
import AVFoundation
import Foundation
import Speech

func put(_ o: [String: Any]) {
  if let d = try? JSONSerialization.data(withJSONObject: o), let s = String(data: d, encoding: .utf8) { print(s) }
}

// Not with FileHandle: outside a run loop, all it ever read stays in memory.
func read(_ n: Int) -> Data? {
  var all = Data(count: n), got = 0
  while got < n {
    let more = all.withUnsafeMutableBytes { Darwin.read(0, $0.baseAddress! + got, n - got) }
    if more < 0 && errno == EINTR { continue }
    guard more > 0 else { return nil }
    got += more
  }
  return all
}

func count(_ s: String) -> Int { s.split(separator: " ").filter { $0.contains(where: \.isLetter) }.count }

// One stretch of speech, used once: an analyzer asked to make up its mind halfway can hang, and leaves out words of what comes after.
actor Stretch {
  private let a: SpeechAnalyzer, t: SpeechTranscriber, f: AVAudioFormat, into: AsyncStream<AnalyzerInput>.Continuation
  private var text = "", live = "", end = 0.0

  init(_ f: AVAudioFormat) async throws {
    self.f = f
    t = Self.recognizer()
    a = SpeechAnalyzer(modules: [t], options: .init(priority: .userInitiated, modelRetention: .processLifetime))
    let sound: AsyncStream<AnalyzerInput>
    (sound, into) = AsyncStream<AnalyzerInput>.makeStream()
    let words = AnalysisContext()
    words.contextualStrings[.general] = ["Dive", "Hey Dive", "Okay Dive"]
    try await a.setContext(words)
    try await a.prepareToAnalyze(in: f)
    try await a.start(inputSequence: sound)
    Task { [t] in
      do { for try await r in t.results { self.add(r) } } catch is CancellationError {} catch { put(["error": "\(error)"]) }
    }
  }

  static func recognizer() -> SpeechTranscriber {
    SpeechTranscriber(locale: Locale(identifier: "en-US"), transcriptionOptions: [], reportingOptions: [.volatileResults, .fastResults], attributeOptions: [.audioTimeRange])
  }

  private func add(_ r: SpeechTranscriber.Result) {
    let s = String(r.text.characters)
    if r.isFinal {
      text += count(s) < count(live) ? live : s
      live = ""
      end = r.text.runs.compactMap { $0.audioTimeRange?.end.seconds }.max() ?? r.range.end.seconds
    } else {
      live = s
    }
    put(["so_far": text + live])
  }

  func feed(_ d: Data) {
    let n = d.count / 2
    guard n > 0, let b = AVAudioPCMBuffer(pcmFormat: f, frameCapacity: AVAudioFrameCount(n)) else { return }
    b.frameLength = AVAudioFrameCount(n)
    d.withUnsafeBytes { _ = memcpy(b.int16ChannelData![0], $0.baseAddress!, n * 2) }
    into.yield(AnalyzerInput(buffer: b))
  }

  func settle(_ turn: Int) async throws {
    into.finish()
    try await a.finalizeAndFinishThroughEndOfInput()
    // The words come by another road, a moment after this says it is done.
    for _ in 0..<15 where !live.isEmpty { try await Task.sleep(nanoseconds: 3_000_000) }
    put(["turn": turn, "text": text + live, "end": end])
  }

  func close() async {
    into.finish()
    await a.cancelAndFinishNow()
  }
}

@main struct Listen {
  static func main() async throws {
    setvbuf(stdout, nil, _IOLBF, 0)
    guard SpeechTranscriber.isAvailable, let f = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [Stretch.recognizer()]), f.commonFormat == .pcmFormatInt16, f.sampleRate == 16000, f.channelCount == 1 else {
      put(["error": "not on this Mac"])
      return
    }
    let (orders, order) = AsyncStream<(UInt8, Data)>.makeStream()
    Thread.detachNewThread {
      while let h = read(5) {
        let n = Int(UInt32(h[1]) | UInt32(h[2]) << 8 | UInt32(h[3]) << 16 | UInt32(h[4]) << 24)
        guard let d = n == 0 ? Data() : read(n) else { break }
        order.yield((h[0], d))
      }
      exit(0)
    }
    var now = try await Stretch(f), next = Task { try await Stretch(f) }
    put(["ready": true])
    for await (kind, d) in orders {
      switch kind {
      case UInt8(ascii: "n"):
        let old = now
        now = try await next.value
        next = Task { try await Stretch(f) }
        Task { await old.close() }
      case UInt8(ascii: "a"): await now.feed(d)
      case UInt8(ascii: "f"):
        let one = now
        Task { try await one.settle(Int(d.first ?? 0)) }
      default: break
      }
    }
  }
}
