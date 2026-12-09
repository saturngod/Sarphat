// sarphat-tts-server: resident qwentts.cpp process for Sarphat's Howard GGUF
// engine. Loads the talker + codec once, then serves one request per stdin
// line so the model stays in memory between segments.
//
// Built by scripts/build_qwentts.sh, which copies this file into the pinned
// qwentts.cpp checkout and adds a CMake target linking qwen-core. Only the
// public qwen.h facade plus the CLI's own header helpers are used.
//
// Command line: the same model / sampling flags as `qwen-tts`
//   --model --codec [--device] [--lang] [--seed] [--max-new] [--temp] [--top-k]
//   [--top-p] [--rep-pen] [--sub-temp] [--sub-top-k] [--sub-top-p]
//   [--codec-chunk-dur] [--no-fa] [--clamp-fp16]
// Unknown flags exit with status 2 so the caller can fall back to the CLI.
//
// Protocol (UTF-8, one record per line, fields separated by TAB; text fields
// must not contain TAB or newline):
//   stdin   S <id> <seed> <ref_wav> <out_path> <text>   synthesize; seed -1 = flag default
//           C <id>                                       cancel request <id> if running
//           Q                                            quit (EOF also quits)
//   stdout  READY <sample_rate>                          once, after the model loaded
//           OK <id> <n_samples>                          out_path holds n_samples raw f32le mono PCM
//           CANCELLED <id>
//           ERR <id> <message>
// Logs go to stderr.

#include "audio-io.h"
#include "qwen.h"
#include "utf8.h"

#include <atomic>
#include <condition_variable>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#if defined(_WIN32)
#    include <fcntl.h>
#    include <io.h>
#endif

static std::mutex              g_mu;
static std::condition_variable g_cv;
static std::deque<std::string> g_queue;
static bool                    g_eof = false;
static std::atomic<long long>  g_cancel_id{ -1 };

static std::vector<std::string> split_tabs(const std::string & s, size_t max_fields) {
    std::vector<std::string> out;
    size_t                   start = 0;
    while (out.size() + 1 < max_fields) {
        size_t tab = s.find('\t', start);
        if (tab == std::string::npos) {
            break;
        }
        out.push_back(s.substr(start, tab - start));
        start = tab + 1;
    }
    out.push_back(s.substr(start));
    return out;
}

static void reply(const std::string & line) {
    std::string clean = line;
    for (char & c : clean) {
        if (c == '\n' || c == '\r') {
            c = ' ';
        }
    }
    fputs(clean.c_str(), stdout);
    fputc('\n', stdout);
    fflush(stdout);
}

// Reads stdin on its own thread so a cancel line is seen while the main
// thread is inside qt_synthesize.
static void reader_thread() {
    std::string line;
    char        buf[8192];
    while (fgets(buf, sizeof(buf), stdin)) {
        line += buf;
        if (line.empty() || line.back() != '\n') {
            continue;
        }
        while (!line.empty() && (line.back() == '\n' || line.back() == '\r')) {
            line.pop_back();
        }
        if (line.size() >= 2 && line[0] == 'C' && line[1] == '\t') {
            g_cancel_id.store(std::atoll(line.c_str() + 2));
        } else if (!line.empty()) {
            std::lock_guard<std::mutex> lk(g_mu);
            g_queue.push_back(line);
            g_cv.notify_one();
        }
        line.clear();
    }
    std::lock_guard<std::mutex> lk(g_mu);
    g_eof = true;
    g_cv.notify_one();
}

struct CancelCtx {
    long long id;
};

static bool cancel_cb(void * ud) {
    return g_cancel_id.load() == ((CancelCtx *) ud)->id;
}

struct RefAudio {
    std::vector<float> samples;
};

int main(int argc, char ** argv) {
#if defined(_WIN32)
    _setmode(_fileno(stdin), _O_BINARY);
    _setmode(_fileno(stdout), _O_BINARY);
#endif
    qt_init_params ip;
    qt_init_default_params(&ip);
    qt_tts_params base;
    qt_tts_default_params(&base);
    const char * lang = "auto";

    for (int i = 1; i < argc; i++) {
        const char * a   = argv[i];
        const bool   has = i + 1 < argc;
        if (!std::strcmp(a, "--model") && has) {
            ip.talker_path = argv[++i];
        } else if (!std::strcmp(a, "--codec") && has) {
            ip.codec_path = argv[++i];
        } else if (!std::strcmp(a, "--device") && has) {
            ip.device = argv[++i];
        } else if (!std::strcmp(a, "--lang") && has) {
            lang = argv[++i];
        } else if (!std::strcmp(a, "--seed") && has) {
            base.seed = (int64_t) std::atoll(argv[++i]);
        } else if (!std::strcmp(a, "--max-new") && has) {
            base.max_new_tokens = std::atoi(argv[++i]);
        } else if (!std::strcmp(a, "--temp") && has) {
            base.temperature = (float) std::atof(argv[++i]);
        } else if (!std::strcmp(a, "--top-k") && has) {
            base.top_k = std::atoi(argv[++i]);
        } else if (!std::strcmp(a, "--top-p") && has) {
            base.top_p = (float) std::atof(argv[++i]);
        } else if (!std::strcmp(a, "--rep-pen") && has) {
            base.repetition_penalty = (float) std::atof(argv[++i]);
        } else if (!std::strcmp(a, "--sub-temp") && has) {
            base.subtalker_temperature = (float) std::atof(argv[++i]);
        } else if (!std::strcmp(a, "--sub-top-k") && has) {
            base.subtalker_top_k = std::atoi(argv[++i]);
        } else if (!std::strcmp(a, "--sub-top-p") && has) {
            base.subtalker_top_p = (float) std::atof(argv[++i]);
        } else if (!std::strcmp(a, "--codec-chunk-dur") && has) {
            ip.codec_chunk_sec = (float) std::atof(argv[++i]);
        } else if (!std::strcmp(a, "--no-fa")) {
            ip.use_fa = false;
        } else if (!std::strcmp(a, "--clamp-fp16")) {
            ip.clamp_fp16 = true;
        } else {
            fprintf(stderr, "[server] unsupported argument: %s\n", a);
            return 2;
        }
    }
    if (!ip.talker_path || !ip.codec_path) {
        fprintf(stderr, "[server] --model and --codec are required\n");
        return 2;
    }

    qt_context * q = qt_init(&ip);
    if (!q) {
        fprintf(stderr, "[server] ERROR: %s\n", qt_last_error());
        return 1;
    }
    reply("READY\t24000");

    std::thread reader(reader_thread);
    reader.detach();  // blocked in fgets at exit; the process ends anyway

    std::map<std::string, std::unique_ptr<RefAudio>> refs;
    while (true) {
        std::string line;
        {
            std::unique_lock<std::mutex> lk(g_mu);
            g_cv.wait(lk, [] { return !g_queue.empty() || g_eof; });
            if (g_queue.empty()) {
                break;  // EOF
            }
            line = g_queue.front();
            g_queue.pop_front();
        }
        if (line == "Q") {
            break;
        }
        std::vector<std::string> f = split_tabs(line, 6);
        if (f.size() != 6 || f[0] != "S") {
            reply("ERR\t-1\tbad request");
            continue;
        }
        const long long   id      = std::atoll(f[1].c_str());
        const long long   seed    = std::atoll(f[2].c_str());
        const std::string ids     = f[1];
        const std::string ref_wav = f[3];
        const std::string out     = f[4];
        std::string       text    = f[5];
        utf8_normalize(text);
        if (text.empty()) {
            reply("ERR\t" + ids + "\tempty text");
            continue;
        }
        if (g_cancel_id.load() == id) {
            reply("CANCELLED\t" + ids);
            continue;
        }

        qt_tts_params p = base;
        p.text          = text.c_str();
        p.lang          = lang;
        if (seed >= 0) {
            p.seed = (int64_t) seed;
        }
        if (!ref_wav.empty()) {
            auto it = refs.find(ref_wav);
            if (it == refs.end()) {
                int     n   = 0;
                float * raw = audio_read_mono(ref_wav.c_str(), 24000, &n);
                if (!raw || n <= 0) {
                    std::free(raw);
                    reply("ERR\t" + ids + "\tcannot read reference wav " + ref_wav);
                    continue;
                }
                auto r = std::make_unique<RefAudio>();
                r->samples.assign(raw, raw + n);
                std::free(raw);
                it = refs.emplace(ref_wav, std::move(r)).first;
            }
            p.ref_audio_24k = it->second->samples.data();
            p.ref_n_samples = (int) it->second->samples.size();
        }
        CancelCtx cc{ id };
        p.cancel           = cancel_cb;
        p.cancel_user_data = &cc;

        qt_audio  audio  = {};
        qt_status status = qt_synthesize(q, &p, &audio);
        if (status == QT_STATUS_CANCELLED) {
            qt_audio_free(&audio);
            reply("CANCELLED\t" + ids);
            continue;
        }
        if (status != QT_STATUS_OK) {
            qt_audio_free(&audio);
            reply("ERR\t" + ids + "\t" + qt_last_error());
            continue;
        }
        FILE * fp = utf8_fopen(out.c_str(), "wb");
        bool   ok = fp != nullptr;
        if (fp) {
            if (audio.n_samples > 0) {
                ok = fwrite(audio.samples, sizeof(float), (size_t) audio.n_samples, fp) == (size_t) audio.n_samples;
            }
            ok = (fclose(fp) == 0) && ok;
        }
        const int n = audio.n_samples;
        qt_audio_free(&audio);
        if (!ok) {
            reply("ERR\t" + ids + "\tcannot write " + out);
            continue;
        }
        reply("OK\t" + ids + "\t" + std::to_string(n));
    }
    qt_free(q);
    return 0;
}
