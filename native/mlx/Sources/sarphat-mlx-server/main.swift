// sarphat-mlx-server: resident Howard 0.6B (Qwen3-TTS fine-tune) on MLX, for
// the Rust app's `mlx` backend on Apple silicon. Loads the model once and
// serves one request per stdin line, with the same protocol as the GGUF server
// (native/qwentts/sarphat-tts-server.cpp), so the Rust side drives both alike.
//
// Command line:
//   --model <dir>   folder with config.json, *.safetensors, tokenizer files, speech_tokenizer/
//   [--temp 0.65] [--top-p 0.90] [--rep-pen 1.05] [--max-new 340] [--lang auto] [--seed N]
// Unknown flags exit with status 2.
//
// Protocol (UTF-8, one record per line, TAB-separated):
//   stdin   S <id> <seed> <ref_wav> <out_path> <text>   synthesize; seed -1 = flag default
//           C <id>                                       cancel request <id> if running
//           Q                                            quit (EOF also quits)
//   stdout  READY <sample_rate>
//           OK <id> <n_samples>                          out_path holds raw f32le mono PCM
//           CANCELLED <id>
//           ERR <id> <message>
// The reference clip is a speaker embedding only (x-vector mode, no transcript).
// Logs (including the library's own prints) go to stderr.

import Foundation
import MLX
import MLXAudioCore
import MLXAudioTTS

// MARK: - stdout for the protocol only

// The model library prints progress with `print`, which would corrupt the
// protocol: keep a private copy of stdout for replies and point fd 1 at stderr.
let protocolFD = dup(STDOUT_FILENO)
dup2(STDERR_FILENO, STDOUT_FILENO)
let protocolOut = FileHandle(fileDescriptor: protocolFD, closeOnDealloc: false)

func reply(_ line: String) {
    let clean = line.replacingOccurrences(of: "\n", with: " ").replacingOccurrences(of: "\r", with: " ")
    protocolOut.write((clean + "\n").data(using: .utf8)!)
}

func log(_ s: String) {
    FileHandle.standardError.write(("[mlx-server] " + s + "\n").data(using: .utf8)!)
}

// MARK: - arguments

struct Options {
    var modelDir: String?
    var temperature: Float = 0.65
    var topP: Float = 0.90
    var repetitionPenalty: Float = 1.05
    var maxTokens = 340
    var language = "auto"
    var seed: Int64 = -1
}

func parseArgs() -> Options {
    var o = Options()
    var args = CommandLine.arguments.dropFirst().makeIterator()
    func value(_ flag: String) -> String {
        guard let v = args.next() else {
            log("missing value for \(flag)")
            exit(2)
        }
        return v
    }
    while let a = args.next() {
        switch a {
        case "--model": o.modelDir = value(a)
        case "--temp": o.temperature = Float(value(a)) ?? o.temperature
        case "--top-p": o.topP = Float(value(a)) ?? o.topP
        case "--rep-pen": o.repetitionPenalty = Float(value(a)) ?? o.repetitionPenalty
        case "--max-new": o.maxTokens = Int(value(a)) ?? o.maxTokens
        case "--lang": o.language = value(a)
        case "--seed": o.seed = Int64(value(a)) ?? o.seed
        default:
            log("unsupported argument: \(a)")
            exit(2)
        }
    }
    if o.modelDir == nil {
        log("--model is required")
        exit(2)
    }
    return o
}

// MARK: - stdin reader (own thread, so a cancel line is seen mid-generation)

final class Inbox: @unchecked Sendable {
    private let cond = NSCondition()
    private var queue: [String] = []
    private var eof = false
    private var runningID: Int64 = -1
    private var runningTask: Task<[Float], Error>?
    private var cancelledID: Int64 = -1

    func push(_ line: String) {
        if line.hasPrefix("C\t") {
            let id = Int64(line.dropFirst(2)) ?? -2
            cond.lock()
            cancelledID = id
            if id == runningID { runningTask?.cancel() }
            cond.unlock()
            return
        }
        cond.lock()
        queue.append(line)
        cond.signal()
        cond.unlock()
    }

    func finish() {
        cond.lock()
        eof = true
        cond.signal()
        cond.unlock()
    }

    /// Next request line; nil at EOF.
    func next() -> String? {
        cond.lock()
        defer { cond.unlock() }
        while queue.isEmpty && !eof { cond.wait() }
        return queue.isEmpty ? nil : queue.removeFirst()
    }

    func isCancelled(_ id: Int64) -> Bool {
        cond.lock()
        defer { cond.unlock() }
        return cancelledID == id
    }

    func setRunning(_ id: Int64, _ task: Task<[Float], Error>?) {
        cond.lock()
        runningID = id
        runningTask = task
        if task != nil && cancelledID == id { task?.cancel() }
        cond.unlock()
    }
}

/// Runs async work from this synchronous main loop.
func blocking<T>(_ body: @escaping @Sendable () async throws -> T) throws -> T {
    let sem = DispatchSemaphore(value: 0)
    nonisolated(unsafe) var result: Result<T, Error>!
    Task.detached {
        do { result = .success(try await body()) } catch { result = .failure(error) }
        sem.signal()
    }
    sem.wait()
    return try result.get()
}

// MARK: - main

let opts = parseArgs()
let model: Qwen3TTSModel
do {
    model = try blocking { try await Qwen3TTSModel.fromModelDirectory(URL(fileURLWithPath: opts.modelDir!)) }
} catch {
    log("ERROR: cannot load model: \(error)")
    exit(1)
}
nonisolated(unsafe) let sharedModel = model
reply("READY\t\(model.sampleRate)")

let inbox = Inbox()
let reader = Thread {
    while let line = readLine(strippingNewline: true) {
        let l = line.hasSuffix("\r") ? String(line.dropLast()) : line
        if !l.isEmpty { inbox.push(l) }
    }
    inbox.finish()
}
reader.start()

var refs: [String: MaterializedArray] = [:]
let params = GenerateParameters(
    maxTokens: opts.maxTokens,
    temperature: opts.temperature,
    topP: opts.topP,
    repetitionPenalty: opts.repetitionPenalty
)

while let line = inbox.next() {
    if line == "Q" { break }
    let f = line.split(separator: "\t", maxSplits: 5, omittingEmptySubsequences: false).map(String.init)
    guard f.count == 6, f[0] == "S", let id = Int64(f[1]) else {
        reply("ERR\t-1\tbad request")
        continue
    }
    let ids = f[1], seed = Int64(f[2]) ?? -1, refWav = f[3], outPath = f[4]
    let text = f[5].trimmingCharacters(in: .whitespacesAndNewlines)
    if text.isEmpty {
        reply("ERR\t\(ids)\tempty text")
        continue
    }
    if inbox.isCancelled(id) {
        reply("CANCELLED\t\(ids)")
        continue
    }

    var ref: MaterializedArray? = nil
    if !refWav.isEmpty {
        if let cached = refs[refWav] {
            ref = cached
        } else {
            do {
                let (_, audio) = try loadAudioArray(from: URL(fileURLWithPath: refWav), sampleRate: model.sampleRate)
                refs[refWav] = audio
                ref = audio
            } catch {
                reply("ERR\t\(ids)\tcannot read reference wav \(refWav): \(error)")
                continue
            }
        }
    }

    let useSeed = seed >= 0 ? seed : opts.seed
    if useSeed >= 0 { MLXRandom.seed(UInt64(useSeed)) }

    nonisolated(unsafe) let refAudio = ref
    let language = opts.language
    let task = Task<[Float], Error>.detached {
        // refText nil: x-vector mode, the same as the Python engine.
        let audio = try await sharedModel.generate(
            text: text, voice: nil, refAudio: refAudio, refText: nil,
            language: language, generationParameters: params
        )
        try Task.checkCancellation()
        return audio.asArray(Float.self)
    }
    inbox.setRunning(id, task)
    let outcome: Result<[Float], Error> = (try? blocking { await task.result }) ?? .failure(CancellationError())
    inbox.setRunning(-1, nil)
    Memory.clearCache()

    switch outcome {
    case .failure(let error) where error is CancellationError || inbox.isCancelled(id):
        reply("CANCELLED\t\(ids)")
    case .failure(let error):
        reply("ERR\t\(ids)\t\(error)")
    case .success(let samples):
        if samples.isEmpty {
            reply("ERR\t\(ids)\tHoward produced no audio")
            continue
        }
        let data = samples.withUnsafeBufferPointer { Data(buffer: $0) }  // little-endian on Apple silicon
        do {
            try data.write(to: URL(fileURLWithPath: outPath))
            reply("OK\t\(ids)\t\(samples.count)")
        } catch {
            reply("ERR\t\(ids)\tcannot write \(outPath): \(error)")
        }
    }
}
exit(0)
