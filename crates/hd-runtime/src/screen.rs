//! Brings pictures into the window with the graphics card. Source of the
//! calls: docs.rs/wgpu.

use egui::{ClippedPrimitive, TexturesDelta};
use egui_wgpu::{Renderer, RendererOptions, ScreenDescriptor};
use hd_runtime::clock::Clock;
use hd_runtime::gpu::{self, Large, Painter, Spared};
use hd_runtime::letters::{CELL, SLOTS};
use hd_runtime::network::{self, Network, Work};
use crate::buttons;
use hd_runtime::video::Shown;
use std::sync::{Arc, Mutex};
use wgpu::*;
use winit::window::Window;

/// Where a picture lies in the window, in pixels of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub left : f32,
    pub top : f32,
    /// How many times larger than the picture.
    pub scale : f32,
}

/// The largest place with the right shape, in the middle of the window. To its
/// left and right at least `room` stays free, for the buttons. `part` of that size
/// is used.
pub fn place(picture : (u32, u32), window : (u32, u32), room : f32, part : f32) -> Place {
    let factor = |window : f32, picture : u32| window / picture as f32;
    let scale = factor(window.0 as f32 - 2.0 * room, picture.0).min(factor(window.1 as f32, picture.1)) * part;
    let border = |window : u32, picture : u32| ((window as f32 - picture as f32 * scale) / 2.0).floor();
    Place { left : border(window.0, picture.0), top : border(window.1, picture.1), scale }
}

/// A picture of the menu.
pub struct Drawing {
    pub shapes : Vec<ClippedPrimitive>,
    /// Pictures that the shapes use, like the letters: what is new and what is
    /// not needed anymore.
    pub textures : TexturesDelta,
    pub pixels_per_point : f32,
}

pub struct Screen {
    instance : Instance,
    /// None while a phone shows something else.
    surface : Option<Surface<'static>>,
    config : SurfaceConfiguration,
    device : Device,
    queue : Queue,
    /// By `Step`.
    pipelines : [RenderPipeline; 4],
    picture : Texture,
    /// The picture with smooth lines.
    enlarged : Texture,
    /// The picture before it is stretched to the size of the window.
    finished : Texture,
    /// Whether a part of `picture` is from a large one.
    has_large : bool,
    /// The colors of `picture`, for the networks.
    colors : Texture,
    /// The better one and the small one.
    networks : Vec<Network>,
    /// What draws `colors` larger: each one takes the result of the one before.
    work : Vec<Work>,
    /// What `work` was made for: what is spared, and whether two are needed.
    work_for : Option<(Spared, bool)>,
    /// What was sent last into `picture`, `inks` and `colors`. Kept so that their
    /// memory can be used again.
    sent : (Vec<[[u8; 4]; 4]>, Vec<[[u8; 4]; 2]>),
    /// Whether there is a letter in `inks`.
    has_letters : bool,
    /// What is in `colors`, and whether `work` has drawn that already.
    drawn : Vec<[u8; 4]>,
    is_drawn : bool,
    /// The large pictures that the parts of `picture` are in.
    large : Texture,
    /// Where the letters are in `picture`, and their colors.
    inks : Texture,
    /// The shapes of the letters, in rows of `IN_ROW`.
    shapes : Texture,
    sampler : Sampler,
    /// What the shader has to know besides the pictures.
    settings : Buffer,
    menu : Renderer,
    /// For `enlarged`, `finished` and the window.
    clocks : [Clock; 3],
    shared : Arc<Mutex<Large>>,
    /// See `set_size`.
    part : f32,
    covers : bool,
}

/// What is drawn with a function of screen.wgsl.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    /// `enlarged`.
    Enlarge,
    /// The window at once.
    Show,
    /// The same into `finished`, and that into the window.
    Finish,
    Stretch,
}

impl Step {
    /// Whether the shader reads what has this number there.
    fn reads(self, binding : u32) -> bool {
        match self {
            Step::Enlarge => binding < 3,
            Step::Show | Step::Finish => true,
            Step::Stretch => matches!(binding, 2 | 4),
        }
    }
}

const ENLARGED : TextureFormat = TextureFormat::Rgba8Unorm;

/// How many letters are next to each other in `shapes`. The shader knows it, too.
const IN_ROW : usize = 32;

/// From this size on one network, which makes a picture twice as large, is not
/// enough.
const TWO_NETWORKS : f32 = 2.0;

/// Larger pictures than this would be more work than one can see.
const LARGEST_SCALE : u32 = 6;

/// Finding the lines of a picture is slow. From this size on the rest of the
/// way is only a mix, so that a larger monitor does not mean more work. A window
/// that fills a monitor of 1920x1080 is just below.
const LARGEST_ENLARGED : f32 = 4.5;

impl Screen {
    /// For pictures of `size`. The painter draws the 3D scenes with the same
    /// graphics card, so that the window can use its pictures.
    pub fn new(window : Arc<Window>, size : (u32, u32)) -> Result<(Screen, Painter), String> {
        let window_size = window.inner_size();
        let instance = gpu::instance();
        let surface = instance.create_surface(window).map_err(|e| e.to_string())?;
        let (adapter, device, queue) = gpu::open(&instance, Some(&surface))?;
        // Phones are too slow for the networks, and the drivers of some cannot
        // even prepare them
        let networks : Vec<Network> = match cfg!(target_os = "android") {
            true => Vec::new(),
            false => [network::LARGE, network::SMALL].map(|text| Network::new(&device, &queue, text)).into(),
        };
        let least = if networks.is_empty() { Spared::Networks } else { Spared::Nothing };

        let (width, height) = (window_size.width.max(1), window_size.height.max(1));
        let mut config = surface.get_default_config(&adapter, width, height).ok_or(hd_runtime::say!("ekran kartı pencereye çizemiyor", "the graphics card cannot draw in the window" | "die Grafikkarte kann nicht in das Fenster zeichnen"))?;
        // The colors of the game go to the window as they are
        let formats = surface.get_capabilities(&adapter).formats;
        config.format = formats.into_iter().find(|format| !format.is_srgb()).unwrap_or(config.format);
        // In step with the monitor, and never more than one picture ahead
        config.present_mode = PresentMode::AutoVsync;
        config.desired_maximum_frame_latency = 1;
        surface.configure(&device, &config);

        let [picture, inks, colors] = inputs(&device, size);
        let steps = [("enlarge", ENLARGED), ("show", config.format), ("show", ENLARGED), ("stretch", config.format)];
        let pipelines = steps.map(|(name, format)| pipeline(&device, name, format));
        let enlarged = texture(&device, ENLARGED, (1, 1), TextureUsages::RENDER_ATTACHMENT);
        let finished = enlarged.clone();
        let sampler = device.create_sampler(&SamplerDescriptor {
            mag_filter : FilterMode::Linear,
            min_filter : FilterMode::Linear,
            ..Default::default()
        });
        let settings = device.create_buffer(&BufferDescriptor {
            label : None,
            size : 16,
            usage : BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation : false,
        });
        let large = texture(&device, TextureFormat::Rgba8Unorm, (1, 1), TextureUsages::empty());
        let shapes_size = ((IN_ROW * CELL) as u32, (SLOTS / IN_ROW * CELL) as u32);
        let shapes = texture(&device, TextureFormat::R8Unorm, shapes_size, TextureUsages::COPY_DST);
        let shared = Arc::new(Mutex::new(Large { spared : least, least, ..Large::default() }));
        let painter = Painter::new(device.clone(), queue.clone(), shared.clone(), !cfg!(target_os = "android"));
        let menu = Renderer::new(&device, config.format, RendererOptions::default());
        let clocks = [0; 3].map(|_| Clock::new(&device, &queue));
        let (work, work_for, drawn, is_drawn) = (Vec::new(), None, Vec::new(), false);
        let (sent, has_letters, has_large) = Default::default();
        let mut screen = Screen {
            instance, surface : Some(surface), config, device, queue, pipelines, picture, enlarged, finished, has_large, colors, networks, work, work_for, sent, has_letters, drawn, is_drawn, large, inks, shapes, sampler,
            settings, menu, clocks, shared,
            part : 1.0,
            covers : false,
        };
        screen.follow_scale();
        Ok((screen, painter))
    }

    /// The window is gone until `attach`.
    pub fn detach(&mut self) {
        self.surface = None;
    }

    /// Draws into this window from now on.
    pub fn attach(&mut self, window : Arc<Window>) -> Result<(), String> {
        let size = window.inner_size();
        self.surface = Some(self.instance.create_surface(window).map_err(|e| e.to_string())?);
        self.resize(size.width, size.height);
        Ok(())
    }

    /// The large pictures have at least as many pixels as the window, and the
    /// enlarged one has the same, unless that would be too many.
    fn follow_scale(&mut self) {
        let scale = self.place().scale;
        self.shared.lock().unwrap().scale = (scale.ceil() as u32).clamp(1, LARGEST_SCALE);
        let size = self.size_at(scale.min(LARGEST_ENLARGED));
        self.enlarged = texture(&self.device, ENLARGED, size, TextureUsages::RENDER_ATTACHMENT);
    }

    /// The size of the picture when it is `scale` times as large.
    fn size_at(&self, scale : f32) -> (u32, u32) {
        let size = |pixels : u32| ((pixels as f32 * scale).round() as u32).max(1);
        (size(self.picture.width()), size(self.picture.height()))
    }

    /// What is drawn smoothly instead of with square pixels: the textures of 3D
    /// scenes, 2D pictures, and letters.
    pub fn set_smooth(&self, soft : bool, sharp : bool, text : bool) {
        let mut shared = self.shared.lock().unwrap();
        (shared.soft, shared.sharp, shared.text) = (soft, sharp, text);
    }

    /// The player came back to the window, so a graphics card that was too slow
    /// may be free again.
    pub fn come_back(&self) {
        self.shared.lock().unwrap().is_back = true;
    }

    /// The window has another size now. It is 0 while the window is minimized.
    pub fn resize(&mut self, width : u32, height : u32) {
        if width > 0 && height > 0 {
            (self.config.width, self.config.height) = (width, height);
            self.surface.iter().for_each(|surface| surface.configure(&self.device, &self.config));
            self.follow_scale();
        }
    }

    /// The next pictures have another size.
    pub fn resize_picture(&mut self, size : (u32, u32)) {
        if size != (self.picture.width(), self.picture.height()) {
            [self.picture, self.inks, self.colors] = inputs(&self.device, size);
            self.has_letters = false;
            // The networks have to read the new one
            (self.work_for, self.drawn) = (None, Vec::new());
            self.follow_scale();
        }
    }

    /// How large the pages are, from 0 to 1, and whether the buttons may cover them.
    pub fn set_size(&mut self, part : f32, covers : bool) {
        if (part, covers) != (self.part, self.covers) {
            (self.part, self.covers) = (part, covers);
            self.follow_scale();
        }
    }

    pub fn place(&self) -> Place {
        let window = (self.config.width, self.config.height);
        place((self.picture.width(), self.picture.height()), window, if self.covers { 0.0 } else { buttons::room(window) }, self.part)
    }

    /// Replaces the picture.
    pub fn load(&mut self, picture : &[Shown]) {
        let (changed, drawing) = {
            let mut shared = self.shared.lock().unwrap();
            // They are new ones after the size of the window has changed
            if let Some(large) = &shared.pictures {
                self.large = large.clone();
            }
            (std::mem::take(&mut shared.letters.changed), shared.drawing())
        };
        for (slot, distances) in changed {
            let origin = Origin3d { x : (slot % IN_ROW * CELL) as u32, y : (slot / IN_ROW * CELL) as u32, z : 0 };
            self.write(&self.shapes, origin, CELL as u32, &distances);
        }
        let (mut numbers, mut inks) = std::mem::take(&mut self.sent);
        numbers.clear();
        numbers.extend(picture.iter().map(|Shown { color, origin }| [*color, origin.rest, origin.parts[0].0, origin.parts[1].0].map(u32::to_le_bytes)));
        self.write(&self.picture, Origin3d::ZERO, self.picture.width(), numbers.as_flattened().as_flattened());
        self.has_large = picture.iter().any(|pixel| pixel.origin.parts[0].0 != 0);
        // Without letters it only has to be emptied once
        let has_letters = picture.iter().any(|pixel| pixel.origin.letter != 0);
        if has_letters || self.has_letters {
            inks.clear();
            inks.extend(picture.iter().map(|pixel| [pixel.origin.letter, pixel.origin.ink].map(u32::to_le_bytes)));
            self.write(&self.inks, Origin3d::ZERO, self.inks.width(), inks.as_flattened().as_flattened());
            self.has_letters = has_letters;
        }
        self.sent = (numbers, inks);
        // Only the networks need them
        if drawing != 3 {
            self.drawn.clear();
            return;
        }
        let colors = picture.iter().map(|pixel| {
            let [b, g, r, _] = pixel.color.to_le_bytes();
            [r, g, b, 255]
        });
        // Many pictures are the same as before, and need no work
        if !colors.clone().eq(self.drawn.iter().copied()) {
            self.drawn.clear();
            self.drawn.extend(colors);
            self.write(&self.colors, Origin3d::ZERO, self.colors.width(), self.drawn.as_flattened());
            self.is_drawn = false;
        }
    }

    /// How large `finished` has to be to lose nothing. None if the window is drawn
    /// at once, because that is not more work or the picture is drawn smoothly.
    fn finished_scale(&self, drawing : u32, largest : u32) -> Option<u32> {
        let is_plain = !self.has_large && !self.has_letters && drawing == 0;
        let scale = if is_plain { 1 } else { largest.max(1) };
        (drawing < 2 && (scale as f32) < self.place().scale).then_some(scale)
    }

    /// Draws the colors of the picture larger with the networks, if that has
    /// not been done yet.
    fn draw_larger(&mut self, encoder : &mut CommandEncoder, spared : Spared) {
        let wanted = Some((spared, self.place().scale > TWO_NETWORKS));
        if self.work_for != wanted {
            // The better one comes first, if there are both
            let small = self.networks.last().unwrap();
            let first = if spared == Spared::Nothing { &self.networks[0] } else { small };
            self.work = vec![first.prepare(&self.device, &self.colors)];
            if self.place().scale > TWO_NETWORKS {
                // The lines are clear by now, so the small one is enough
                self.work.push(small.prepare(&self.device, &self.work[0].result));
            }
            self.work_for = wanted;
            self.is_drawn = false;
        }
        if !self.is_drawn {
            self.work.iter().for_each(|work| work.run(encoder));
            self.is_drawn = true;
        }
    }

    /// Replaces a part of a picture that is `width` pixels wide and begins at `origin`.
    fn write(&self, texture : &Texture, origin : Origin3d, width : u32, bytes : &[u8]) {
        let row = width * texture.format().block_copy_size(None).unwrap();
        let rows = TexelCopyBufferLayout { offset : 0, bytes_per_row : Some(row), rows_per_image : None };
        let size = Extent3d { width, height : bytes.len() as u32 / row, depth_or_array_layers : 1 };
        self.queue.write_texture(TexelCopyTextureInfo { origin, ..texture.as_image_copy() }, bytes, rows, size);
    }

    /// Draws the picture into the window, and the menu over it. Waits for the
    /// monitor if it is behind.
    pub fn show(&mut self, menu : Option<Drawing>) -> Result<(), String> {
        let Some(mut menu) = menu else { return self.draw(None) };
        // The next drawings count on these, also if nobody can see this one
        for (id, changes) in menu.textures.set.drain() {
            changes.iter().for_each(|change| self.menu.update_texture(&self.device, &self.queue, id, change));
        }
        let result = self.draw(Some(&menu));
        menu.textures.free.drain().for_each(|id| self.menu.free_texture(&id));
        result
    }

    fn draw(&mut self, menu : Option<&Drawing>) -> Result<(), String> {
        use CurrentSurfaceTexture::*;
        let Some(surface) = &self.surface else { return Ok(()) };
        let target = match surface.get_current_texture() {
            Success(target) | Suboptimal(target) => target,
            // Nobody can see the window, or it has just changed: the next
            // picture comes soon
            Timeout | Occluded => return Ok(()),
            Outdated => {
                surface.configure(&self.device, &self.config);
                return Ok(());
            }
            Lost | Validation => return Err(hd_runtime::say!("ekran kartıyla bağlantı koptu", "the connection to the graphics card was lost" | "die Verbindung zur Grafikkarte ist abgebrochen")),
        };
        let view = target.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let _ = self.device.poll(PollType::Poll);
        let (drawing, spared, text, largest) = {
            let mut shared = self.shared.lock().unwrap();
            let is_drawn = [shared.drawing() == 2, self.finished_scale(shared.drawing(), shared.largest).is_some(), true];
            let times = self.clocks.iter().zip(is_drawn).filter(|(_, is_drawn)| *is_drawn);
            shared.window_time = times.map(|(clock, _)| clock.time()).sum();
            (shared.drawing(), shared.spared, shared.text, shared.largest)
        };
        let settings = [drawing, text as u32, self.has_letters as u32, 0].map(u32::to_le_bytes);
        self.queue.write_buffer(&self.settings, 0, settings.as_flattened());
        if drawing == 2 {
            let enlarged = self.enlarged.create_view(&Default::default());
            self.draw_picture(&mut begin(&mut encoder, &enlarged, self.clocks[0].writes()), Step::Enlarge, &self.enlarged);
        } else if drawing == 3 {
            self.draw_larger(&mut encoder, spared);
        }
        let mut enlarged = if drawing == 3 { &self.work.last().unwrap().result } else { &self.enlarged };
        let mut step = Step::Show;
        if let Some(scale) = self.finished_scale(drawing, largest) {
            let size = self.size_at(scale as f32);
            if size != (self.finished.width(), self.finished.height()) {
                self.finished = texture(&self.device, ENLARGED, size, TextureUsages::RENDER_ATTACHMENT);
            }
            let finished = self.finished.create_view(&Default::default());
            self.draw_picture(&mut begin(&mut encoder, &finished, self.clocks[1].writes()), Step::Finish, enlarged);
            (step, enlarged) = (Step::Stretch, &self.finished);
        }
        let size_in_pixels = [self.config.width, self.config.height];
        let menu = menu.map(|menu| (&menu.shapes, ScreenDescriptor { size_in_pixels, pixels_per_point : menu.pixels_per_point }));
        if let Some((shapes, size)) = &menu {
            // It only has commands of its own for shapes that we do not use
            self.menu.update_buffers(&self.device, &self.queue, &mut encoder, shapes, size);
        }
        let mut pass = begin(&mut encoder, &view, self.clocks[2].writes());
        let Place { left, top, scale } = self.place();
        let (width, height) = self.size_at(scale);
        pass.set_viewport(left, top, width as f32, height as f32, 0.0, 1.0);
        self.draw_picture(&mut pass, step, enlarged);
        // Ends the pass when it is dropped
        let mut pass = pass.forget_lifetime();
        if let Some((shapes, size)) = &menu {
            self.menu.render(&mut pass, shapes, size);
        }
        drop(pass);
        self.clocks.iter().for_each(|clock| clock.stop(&mut encoder));
        let commands = encoder.finish();
        self.queue.submit([commands]);
        self.clocks.iter().for_each(Clock::read);
        self.queue.present(target);
        Ok(())
    }

    fn draw_picture(&self, pass : &mut RenderPass, step : Step, enlarged : &Texture) {
        let pipeline = &self.pipelines[step as usize];
        let large = self.large.create_view(&TextureViewDescriptor { dimension : Some(TextureViewDimension::D2Array), ..Default::default() });
        let [picture, enlarged, inks, shapes] = [&self.picture, enlarged, &self.inks, &self.shapes].map(|texture| texture.create_view(&Default::default()));
        let resources = [
            BindingResource::TextureView(&picture),
            BindingResource::TextureView(&large),
            BindingResource::Sampler(&self.sampler),
            self.settings.as_entire_binding(),
            BindingResource::TextureView(&enlarged),
            BindingResource::TextureView(&inks),
            BindingResource::TextureView(&shapes),
        ];
        let entries = resources.into_iter().zip(0..).map(|(resource, binding)| BindGroupEntry { binding, resource });
        // Each has a place only for what it reads
        let entries : Vec<_> = entries.filter(|entry| step.reads(entry.binding)).collect();
        let bindings = self.device.create_bind_group(&BindGroupDescriptor {
            label : None,
            layout : &pipeline.get_bind_group_layout(0),
            entries : &entries,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        pass.draw(0..4, 0..1);
    }
}

/// Begins to draw into an empty picture.
fn begin<'a>(encoder : &'a mut CommandEncoder, view : &TextureView, timestamp_writes : Option<RenderPassTimestampWrites>) -> RenderPass<'a> {
    encoder.begin_render_pass(&RenderPassDescriptor {
        color_attachments : &[Some(RenderPassColorAttachment {
            view,
            depth_slice : None,
            resolve_target : None,
            ops : Operations { load : LoadOp::Clear(Color::BLACK), store : StoreOp::Store },
        })],
        timestamp_writes,
        ..Default::default()
    })
}

/// What `Screen::load` fills: the four numbers of a `Shown` for the picture, the
/// two for its letters, and the plain colors.
fn inputs(device : &Device, size : (u32, u32)) -> [Texture; 3] {
    [TextureFormat::Rgba32Uint, TextureFormat::Rg32Uint, network::COLORS].map(|format| texture(device, format, size, TextureUsages::COPY_DST))
}

/// A picture that a shader can read.
fn texture(device : &Device, format : TextureFormat, size : (u32, u32), usage : TextureUsages) -> Texture {
    device.create_texture(&TextureDescriptor {
        label : None,
        size : Extent3d { width : size.0, height : size.1, depth_or_array_layers : 1 },
        mip_level_count : 1,
        sample_count : 1,
        dimension : TextureDimension::D2,
        format,
        usage : TextureUsages::TEXTURE_BINDING | usage,
        view_formats : &[],
    })
}

/// Draws one rectangle with the function `name` of `screen.wgsl`.
fn pipeline(device : &Device, name : &str, format : TextureFormat) -> RenderPipeline {
    let shader = gpu::shader(device, concat!(include_str!("edges.wgsl"), include_str!("screen.wgsl")));
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label : None,
        layout : None, // as the shader says
        vertex : VertexState { module : &shader, entry_point : None, compilation_options : Default::default(), buffers : &[] },
        primitive : PrimitiveState { topology : PrimitiveTopology::TriangleStrip, ..Default::default() },
        depth_stencil : None,
        multisample : Default::default(),
        fragment : Some(FragmentState {
            module : &shader,
            entry_point : Some(name),
            compilation_options : Default::default(),
            targets : &[Some(format.into())],
        }),
        multiview_mask : None,
        cache : None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The picture is as large as possible, keeps its shape and is in the
    /// middle.
    #[test]
    fn picture_fits_the_window() {
        assert_eq!(place((100, 50), (200, 100), 0.0, 1.0), Place { left : 0.0, top : 0.0, scale : 2.0 });
        assert_eq!(place((100, 50), (350, 100), 0.0, 1.0), Place { left : 75.0, top : 0.0, scale : 2.0 });
        assert_eq!(place((100, 50), (150, 200), 0.0, 1.0), Place { left : 0.0, top : 62.0, scale : 1.5 });
        assert_eq!(place((100, 50), (200, 100), 25.0, 1.0), Place { left : 25.0, top : 12.0, scale : 1.5 });
        assert_eq!(place((100, 50), (200, 100), 0.0, 0.5), Place { left : 50.0, top : 25.0, scale : 1.0 });
    }

    /// The graphics card understands both shaders of the window. Mistakes in
    /// them are found when a pipeline is made, and make it panic.
    #[test]
    fn shaders() {
        match gpu::open(&gpu::instance(), None) {
            Ok((_, device, _)) => ["enlarge", "show", "stretch"].iter().for_each(|name| drop(pipeline(&device, name, ENLARGED))),
            Err(error) => eprintln!("no graphics card, skipped: {error}"),
        }
    }
}
