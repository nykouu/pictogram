//! Draws icons on worker threads and keeps the results for a while.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    sync::{Arc, Condvar, Mutex},
    thread,
};

use gtk::{gdk, gio, glib, prelude::*};
use pictogram_core::{scheme, Palette, Source};

use crate::icon_image::IconImage;

/// How a picture is colored before it is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ink {
    AsDrawn,
    /// Symbolic icons take the color of the text around them.
    Symbolic(&'static str),
    /// Shapes marked with the desktop's colors take a light or dark style's
    /// colors and this accent, as on KDE. Others stay as drawn.
    Scheme { dark: bool, accent: &'static str },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Request {
    pub source: Source,
    pub ink: Ink,
    /// Side in device pixels.
    pub pixels: i32,
}

struct Pixels {
    data: Vec<u8>,
    stride: usize,
}

type Done = (Request, Option<Pixels>);

#[derive(Default)]
struct Queue {
    jobs: Mutex<Vec<Request>>,
    ready: Condvar,
}

struct Cached {
    texture: Option<gdk::Texture>,
    used: u64,
}

pub struct Renderer {
    queue: Arc<Queue>,
    cache: RefCell<HashMap<Request, Cached>>,
    waiting: RefCell<HashMap<Request, Vec<glib::WeakRef<IconImage>>>>,
    clock: Cell<u64>,
    bytes: Cell<usize>,
}

const CACHE_BYTES: usize = 128 * 1024 * 1024;

thread_local! {
    static SHARED: std::rc::Rc<Renderer> = Renderer::start();
}

impl Renderer {
    pub fn shared() -> std::rc::Rc<Self> {
        SHARED.with(Clone::clone)
    }

    fn start() -> std::rc::Rc<Self> {
        let queue = Arc::new(Queue::default());
        let (tx, rx) = async_channel::unbounded::<Done>();
        let workers = thread::available_parallelism().map_or(2, |n| n.get()).saturating_sub(1).clamp(1, 8);
        for _ in 0..workers {
            let (queue, tx) = (queue.clone(), tx.clone());
            thread::spawn(move || loop {
                let job = {
                    let mut jobs = queue.jobs.lock().unwrap();
                    // The newest request comes first: it is the one on screen.
                    loop {
                        match jobs.pop() {
                            Some(job) => break job,
                            None => jobs = queue.ready.wait(jobs).unwrap(),
                        }
                    }
                };
                let pixels = draw(&job);
                if tx.send_blocking((job, pixels)).is_err() {
                    return;
                }
            });
        }
        glib::spawn_future_local(async move {
            while let Ok((request, pixels)) = rx.recv().await {
                Renderer::shared().finish(request, pixels);
            }
        });
        std::rc::Rc::new(Self {
            queue,
            cache: RefCell::default(),
            waiting: RefCell::default(),
            clock: Cell::new(0),
            bytes: Cell::new(0),
        })
    }

    /// The drawn icon if it is at hand. Otherwise `image` hears about it later.
    /// The inner option is `None` for a picture that can't be drawn.
    pub fn request(&self, request: &Request, image: &IconImage) -> Option<Option<gdk::Texture>> {
        self.clock.set(self.clock.get() + 1);
        if let Some(hit) = self.cache.borrow_mut().get_mut(request) {
            hit.used = self.clock.get();
            return Some(hit.texture.clone());
        }
        let mut waiting = self.waiting.borrow_mut();
        let images = waiting.entry(request.clone()).or_default();
        if images.is_empty() {
            self.queue.jobs.lock().unwrap().push(request.clone());
            self.queue.ready.notify_one();
        }
        images.push(image.downgrade());
        None
    }

    /// `image` no longer needs this. Nobody else waiting means it isn't drawn.
    pub fn cancel(&self, request: &Request, image: &IconImage) {
        let mut waiting = self.waiting.borrow_mut();
        let Some(images) = waiting.get_mut(request) else { return };
        images.retain(|w| w.upgrade().is_some_and(|i| i != *image));
        if images.is_empty() {
            let mut jobs = self.queue.jobs.lock().unwrap();
            if let Some(at) = jobs.iter().rposition(|j| j == request) {
                jobs.remove(at);
                waiting.remove(request);
            }
            // Not in the queue: a worker has it, and `finish` will clean up.
        }
    }

    /// Forgets everything, for when files may have changed on disk.
    pub fn clear(&self) {
        self.cache.borrow_mut().clear();
        self.bytes.set(0);
    }

    fn finish(&self, request: Request, pixels: Option<Pixels>) {
        let size = request.pixels;
        let texture = pixels.map(|p| {
            let bytes = glib::Bytes::from_owned(p.data);
            gdk::MemoryTexture::new(size, size, gdk::MemoryFormat::B8g8r8a8Premultiplied, &bytes, p.stride).upcast()
        });
        let images = self.waiting.borrow_mut().remove(&request).unwrap_or_default();
        self.keep(request.clone(), texture.clone());
        for image in images.iter().filter_map(|w| w.upgrade()) {
            image.drawn(&request, texture.as_ref());
        }
    }

    fn keep(&self, request: Request, texture: Option<gdk::Texture>) {
        let cost = |r: &Request| (r.pixels * r.pixels * 4) as usize;
        let mut cache = self.cache.borrow_mut();
        self.bytes.set(self.bytes.get() + cost(&request));
        if let Some(_old) = cache.insert(request.clone(), Cached { texture, used: self.clock.get() }) {
            self.bytes.set(self.bytes.get() - cost(&request));
        }
        if self.bytes.get() > CACHE_BYTES {
            // Drop the older half in one go rather than a little every time.
            let mut ages: Vec<u64> = cache.values().map(|c| c.used).collect();
            let middle = ages.len() / 2;
            let cut = *ages.select_nth_unstable(middle).1;
            cache.retain(|_, c| c.used > cut);
            self.bytes.set(cache.keys().map(cost).sum());
        }
    }
}

fn draw(request: &Request) -> Option<Pixels> {
    let mut bytes = match &request.source {
        Source::Disk(path) => fs::read(path).ok()?,
        Source::Memory(bytes) => bytes.to_vec(),
    };
    if let Ink::Scheme { dark, accent } = request.ink {
        let palette = if dark { Palette::dark(accent) } else { Palette::light(accent) };
        if let Some(recolored) = scheme::recolor(&bytes, &palette) {
            bytes = recolored;
        }
    }
    let size = request.pixels;
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, size, size).ok()?;
    {
        let cr = cairo::Context::new(&surface).ok()?;
        if bytes.starts_with(b"\x89PNG") {
            let png = cairo::ImageSurface::create_from_png(&mut bytes.as_slice()).ok()?;
            let scale = f64::from(size) / f64::from(png.width().max(png.height()).max(1));
            cr.scale(scale, scale);
            cr.set_source_surface(&png, 0.0, 0.0).ok()?;
            cr.paint().ok()?;
        } else {
            // Read from memory and without a base address, so a picture can't
            // pull in other files.
            let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(bytes));
            let mut svg = rsvg::Loader::new().read_stream(&stream, None::<&gio::File>, None::<&gio::Cancellable>).ok()?;
            if let Ink::Symbolic(color) = request.ink {
                // What GTK does to symbolic icons.
                let css = format!(
                    "rect,circle,path,ellipse,polygon {{ fill: {color} !important; }} \
                     .warning {{ fill: #e5a50a !important; }} .error {{ fill: #e01b24 !important; }} .success {{ fill: #2ec27e !important; }}"
                );
                svg.set_stylesheet(&css).ok()?;
            }
            let area = cairo::Rectangle::new(0.0, 0.0, f64::from(size), f64::from(size));
            rsvg::CairoRenderer::new(&svg).render_document(&cr, &area).ok()?;
        }
    }
    surface.flush();
    let stride = surface.stride() as usize;
    let data = surface.data().ok()?.to_vec();
    Some(Pixels { data, stride })
}
