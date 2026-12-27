//! The microphone through PipeWire: 16 kHz mono f32 on a thread of its own.

use pipewire as pw;
use pw::{properties::properties, spa};
use pw::metadata::Metadata;
use pw::types::ObjectType;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc;
use std::thread::JoinHandle;

const RATE: u32 = 16_000;
/// 20 ms.
const QUANTUM: u32 = RATE / 50;

pub struct Mic {
    stop: pw::channel::Sender<()>,
    thread: Option<JoinHandle<()>>,
}

/// An audio source of PipeWire: the node's name is what a stream connects to.
struct Source {
    node: String,
    description: String,
}

#[derive(serde::Deserialize)]
struct DefaultName {
    name: String,
}

/// Real microphones and other sources, no monitors of outputs (those are ports of sinks). The default is first.
fn sources() -> Result<Vec<Source>, String> {
    let e = |e: pw::Error| e.to_string();
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None).map_err(e)?;
    let context = pw::context::ContextRc::new(&mainloop, None).map_err(e)?;
    let core = context.connect_rc(None).map_err(e)?;
    let registry = core.get_registry_rc().map_err(e)?;
    let found = Rc::new(RefCell::new(Vec::<Source>::new()));
    let default = Rc::new(RefCell::new(None::<String>));
    let metadata = Rc::new(RefCell::new(Vec::new()));
    let (found_in, default_in, metadata_in, registry_in) = (found.clone(), default.clone(), metadata.clone(), registry.downgrade());
    let _global = registry
        .add_listener_local()
        .global(move |object| {
            let Some(props) = object.props else { return };
            match object.type_ {
                ObjectType::Node if props.get("media.class") == Some("Audio/Source") => {
                    let node = props.get("node.name").unwrap_or_default().to_string();
                    let description = props.get("node.description").or(props.get("node.nick")).unwrap_or(&node).to_string();
                    found_in.borrow_mut().push(Source { node, description });
                }
                ObjectType::Metadata if props.get("metadata.name") == Some("default") => {
                    let Some(registry) = registry_in.upgrade() else { return };
                    let Ok(meta) = registry.bind::<Metadata, _>(object) else { return };
                    let default = default_in.clone();
                    let listener = meta
                        .add_listener_local()
                        .property(move |_, key, _, value| {
                            if key == Some("default.audio.source") {
                                *default.borrow_mut() = value.and_then(|v| sonic_rs::from_str::<DefaultName>(v).ok()).map(|d| d.name);
                            }
                            0
                        })
                        .register();
                    metadata_in.borrow_mut().push((meta, listener));
                }
                _ => {}
            }
        })
        .register();
    // The first answer brings the objects, the second one the properties of the metadata that was bound meanwhile.
    let rounds = Rc::new(Cell::new(0));
    let pending = Rc::new(Cell::new(core.sync(0).map_err(e)?));
    let (rounds_in, pending_in, looper, core_in) = (rounds.clone(), pending.clone(), mainloop.clone(), core.clone());
    let _done = core
        .add_listener_local()
        .done(move |id, seq| {
            if id != pw::core::PW_ID_CORE || seq != pending_in.get() {
                return;
            }
            rounds_in.set(rounds_in.get() + 1);
            match (rounds_in.get(), core_in.sync(0)) {
                (1, Ok(next)) => pending_in.set(next),
                _ => looper.quit(),
            }
        })
        .register();
    mainloop.run();
    let mut found = found.take();
    if let Some(name) = default.take() {
        found.sort_by_key(|s| s.node != name);
    }
    Ok(found)
}

impl Mic {
    /// Names of all microphones, the system default first.
    pub fn list() -> Vec<String> {
        sources().map(|s| s.into_iter().map(|s| s.description).collect()).unwrap_or_default()
    }

    /// `name` is one of `list`, None is the system default.
    /// PipeWire moves the stream to another source when its own is unplugged, so nothing is ever lost here.
    pub fn open(name: Option<&str>, on_audio: impl FnMut(&[f32]) + Send + 'static, _: impl FnOnce(String) + Send + 'static) -> Result<Self, String> {
        let sources = sources().map_err(|e| format!("Cannot reach the audio system: {e}"))?;
        let source = match name {
            Some(wanted) => Some(sources.iter().find(|s| s.description == wanted).ok_or_else(|| format!("There is no microphone called {wanted}."))?),
            None => sources.first(),
        };
        let device = name.and_then(|_| source).map(|s| s.node.clone());
        let (stop, quit) = pw::channel::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            let result = run(device, on_audio, quit, &ready_tx);
            if let Err(e) = result {
                let _ = ready_tx.send(Err(e));
            }
        });
        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Mic { stop, thread: Some(thread) }),
            Ok(Err(e)) => Err(format!("Cannot open the microphone: {e}")),
            Err(_) => Err("Cannot open the microphone: the audio thread died.".into()),
        }
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(
    device: Option<String>,
    mut on_audio: impl FnMut(&[f32]) + Send + 'static,
    quit: pw::channel::Receiver<()>,
    ready: &mpsc::Sender<Result<(), String>>,
) -> Result<(), String> {
    let e = |e: pw::Error| e.to_string();
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None).map_err(e)?;
    let context = pw::context::ContextRc::new(&mainloop, None).map_err(e)?;
    let core = context.connect_rc(None).map_err(e)?;
    let mut props = properties! {
        *pw::keys::MEDIA_TYPE => "Audio",
        *pw::keys::MEDIA_CATEGORY => "Capture",
        *pw::keys::MEDIA_ROLE => "Communication",
        *pw::keys::NODE_LATENCY => format!("{QUANTUM}/{RATE}"),
    };
    if let Some(device) = device {
        // The key of PW_KEY_TARGET_OBJECT, which the crate names only behind a version feature.
        props.insert("target.object", device);
    }
    let stream = pw::stream::StreamBox::new(&core, "flamewake-mic", props).map_err(e)?;
    let mut samples: Vec<f32> = Vec::with_capacity(4 * QUANTUM as usize);
    let _listener = stream
        .add_local_listener_with_user_data(())
        .process(move |stream, _| {
            let Some(mut buffer) = stream.dequeue_buffer() else { return };
            let Some(data) = buffer.datas_mut().first_mut() else { return };
            let (offset, size) = (data.chunk().offset() as usize, data.chunk().size() as usize);
            let Some(bytes) = data.data() else { return };
            let Some(bytes) = bytes.get(offset..offset + size) else { return };
            samples.clear();
            samples.extend(bytes.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().expect("four bytes"))));
            on_audio(&samples);
        })
        .register()
        .map_err(e)?;
    let mut info = spa::param::audio::AudioInfoRaw::new();
    info.set_format(spa::param::audio::AudioFormat::F32LE);
    info.set_rate(RATE);
    info.set_channels(1);
    let object = spa::pod::Object {
        type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: spa::param::ParamType::EnumFormat.as_raw(),
        properties: info.into(),
    };
    let bytes = spa::pod::serialize::PodSerializer::serialize(std::io::Cursor::new(Vec::new()), &spa::pod::Value::Object(object))
        .map_err(|e| format!("{e:?}"))?
        .0
        .into_inner();
    let mut params = [spa::pod::Pod::from_bytes(&bytes).ok_or("bad audio format")?];
    stream
        .connect(
            spa::utils::Direction::Input,
            None,
            pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS | pw::stream::StreamFlags::RT_PROCESS,
            &mut params,
        )
        .map_err(e)?;
    let looper = mainloop.clone();
    let _quit = quit.attach(mainloop.loop_(), move |()| looper.quit());
    let _ = ready.send(Ok(()));
    mainloop.run();
    Ok(())
}
