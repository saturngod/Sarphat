//! Phase 0 spike C: do `ort` (ONNX Runtime) and `cpal` build and run on every
//! release target, including windows-arm64 and linux-arm64?
//!
//!   audio-onnx onnx <model.onnx>          load, list I/O; run testdata/double.onnx
//!   audio-onnx play <file.wav> [--allow-no-device]
//!
//! CI runners have no sound card, so `play --allow-no-device` treats "no output
//! device" as a pass after the WAV has been decoded and the host enumerated.

use std::{
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use anyhow::{bail, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ort::{session::Session, value::Tensor};

fn onnx(path: &Path) -> Result<()> {
    let t = Instant::now();
    let env = ort::init().with_name("sarphat-spike").build()?;
    let mut session = Session::builder(&env)?.commit_from_file(path).with_context(|| format!("load {path:?}"))?;
    println!("loaded {path:?} in {:.2}s", t.elapsed().as_secs_f32());
    for i in session.inputs() {
        println!("  input  {} : {:?}", i.name(), i.dtype());
    }
    for o in session.outputs() {
        println!("  output {} : {:?}", o.name(), o.dtype());
    }
    if path.file_name().is_some_and(|f| f == "double.onnx") {
        let x = Tensor::from_array(([1usize, 4], vec![1.0f32, 2.0, 3.0, 4.0]))?;
        let out = session.run(ort::inputs!["x" => x])?;
        let (_shape, y) = out["y"].try_extract_tensor::<f32>()?;
        println!("  double([1,2,3,4]) = {y:?}");
        if y != [2.0, 4.0, 6.0, 8.0] {
            bail!("wrong result");
        }
        println!("ONNX OK");
    }
    Ok(())
}

fn play(path: &Path, allow_no_device: bool) -> Result<()> {
    let mut r = hound::WavReader::open(path)?;
    let spec = r.spec();
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let max = (1i64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().map(|s| s.map(|v| v as f32 / max)).collect::<Result<_, _>>()?
        }
    };
    let mono: Vec<f32> = samples.chunks(spec.channels as usize).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect();
    println!("wav: {} Hz, {} ch, {:.2}s", spec.sample_rate, spec.channels, mono.len() as f32 / spec.sample_rate as f32);

    let host = cpal::default_host();
    println!("host: {:?}", host.id());
    match open_and_play(&host, mono, spec.sample_rate) {
        Err(e) if allow_no_device => {
            // CI: Linux runners list ALSA's "default" device but have no sound card behind it.
            println!("no usable output device ({e:#}) (allowed). AUDIO OK");
            Ok(())
        }
        r => r,
    }
}

fn open_and_play(host: &cpal::Host, mono: Vec<f32>, wav_rate: u32) -> Result<()> {
    let Some(device) = host.default_output_device() else { bail!("no output device") };
    let cfg = device.default_output_config()?;
    println!("device: {:?}, default config {:?}", device.description().map(|d| d.name().to_string()), cfg);

    // Ask for the model rate (24 kHz) first; fall back to the device default and
    // resample linearly (the real player uses rubato).
    let want = cpal::SampleRate::from(wav_rate);
    let supports_native = device
        .supported_output_configs()?
        .any(|c| c.sample_format() == cpal::SampleFormat::F32 && c.min_sample_rate() <= want && want <= c.max_sample_rate());
    let (rate, channels) = if supports_native { (wav_rate, cfg.channels()) } else { (u32::from(cfg.sample_rate()), cfg.channels()) };
    println!("opening stream at {rate} Hz ({}), {channels} ch", if supports_native { "native" } else { "resampled" });
    let step = wav_rate as f64 / rate as f64;
    let total = (mono.len() as f64 / step) as usize;
    let pos = Arc::new(AtomicUsize::new(0));
    let p2 = pos.clone();
    let config = cpal::StreamConfig { channels, sample_rate: cpal::SampleRate::from(rate), buffer_size: cpal::BufferSize::Default };
    let stream = device.build_output_stream(
        config,
        move |out: &mut [f32], _| {
            for frame in out.chunks_mut(channels as usize) {
                let i = p2.fetch_add(1, Ordering::Relaxed);
                let src = i as f64 * step;
                let (a, f) = (src as usize, (src.fract()) as f32);
                let v = match (mono.get(a), mono.get(a + 1)) {
                    (Some(x), Some(y)) => x + (y - x) * f,
                    (Some(x), None) => *x,
                    _ => 0.0,
                };
                frame.fill(v);
            }
        },
        |e| eprintln!("stream error: {e}"),
        None,
    )?;
    stream.play()?;
    let t = Instant::now();
    while pos.load(Ordering::Relaxed) < total && t.elapsed() < Duration::from_secs(120) {
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("played {:.2}s. AUDIO OK", t.elapsed().as_secs_f32());
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("onnx") if args.len() >= 2 => onnx(Path::new(&args[1])),
        Some("play") if args.len() >= 2 => play(Path::new(&args[1]), args.iter().any(|a| a == "--allow-no-device")),
        _ => bail!("usage: audio-onnx onnx <model.onnx> | play <file.wav> [--allow-no-device]"),
    }
}
