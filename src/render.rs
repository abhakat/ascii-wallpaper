use std::ffi::c_void;
use std::path::Path;
use std::ptr::NonNull;

use wgpu::rwh::{AppKitDisplayHandle, AppKitWindowHandle, RawDisplayHandle, RawWindowHandle};

use crate::color;
use crate::config::{Config, INK_LEVELS, Ink, Mode};
use crate::glyphs::{self, SUB};

const STYLE_SHADER: &str = include_str!("../shaders/style.wgsl");
const MATCH_SHADER: &str = include_str!("../shaders/match.wgsl");
const COMPOSE_SHADER: &str = include_str!("../shaders/compose.wgsl");
const GREAT_WAVE: &[u8] = include_bytes!("../assets/great-wave.jpg");
const SURFACE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
const OFFSCREEN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const FRAME_UNIFORM_SIZE: u64 = 32;
const STYLE_UNIFORM_SIZE: u64 = 64 + 16 * INK_LEVELS as u64;

/// Draws each display in three passes: the source shader renders SUB x SUB
/// samples per character cell, the match pass picks the glyph whose shape best
/// fits each cell's samples, and the compose pass draws those glyphs.
pub struct Renderer {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    source_layout: wgpu::BindGroupLayout,
    style_layout: wgpu::BindGroupLayout,
    source_pipeline: wgpu::RenderPipeline,
    smooth_pipeline: wgpu::RenderPipeline,
    match_pipeline: wgpu::RenderPipeline,
    compose_pipeline: wgpu::RenderPipeline,
    image_view: wgpu::TextureView,
    image_size: [f32; 2],
    image_sampler: wgpu::Sampler,
}

pub struct Display {
    surface: wgpu::Surface<'static>,
    size: [u32; 2],
    scale: f64,
    frame_buffer: wgpu::Buffer,
    style_buffer: wgpu::Buffer,
    passes: Passes,
}

struct Passes {
    characters: bool,
    sample_uv: [f32; 2],
    samples_view: wgpu::TextureView,
    matched_view: wgpu::TextureView,
    source_bind_group: wgpu::BindGroup,
    match_bind_group: wgpu::BindGroup,
    compose_bind_group: wgpu::BindGroup,
}

impl Renderer {
    pub fn new(source_wgsl: &str) -> Renderer {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            ..Default::default()
        }))
        .expect("a Metal adapter");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a Metal device");

        let sampler_entry = wgpu::BindGroupLayoutEntry {
            binding: 2,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let source_layout = bind_group_layout(&device, &[uniform_entry(0), texture_entry(1, true), sampler_entry]);
        let style_layout = bind_group_layout(
            &device,
            &[uniform_entry(0), texture_entry(1, false), texture_entry(2, false)],
        );

        let source_pipeline = pipeline(&device, &source_layout, source_wgsl, OFFSCREEN_FORMAT);
        let smooth_pipeline = pipeline(&device, &source_layout, source_wgsl, SURFACE_FORMAT);
        let match_pipeline = pipeline(
            &device,
            &style_layout,
            &format!("{STYLE_SHADER}\n{MATCH_SHADER}"),
            OFFSCREEN_FORMAT,
        );
        let compose_pipeline = pipeline(
            &device,
            &style_layout,
            &format!("{STYLE_SHADER}\n{COMPOSE_SHADER}"),
            SURFACE_FORMAT,
        );
        let image_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let (image_view, image_size) = upload_image(&device, &queue, &image::RgbaImage::new(1, 1));

        Renderer {
            instance,
            adapter,
            device,
            queue,
            source_layout,
            style_layout,
            source_pipeline,
            smooth_pipeline,
            match_pipeline,
            compose_pipeline,
            image_view,
            image_size,
            image_sampler,
        }
    }

    pub fn set_source(&mut self, source_wgsl: &str) {
        self.source_pipeline = pipeline(&self.device, &self.source_layout, source_wgsl, OFFSCREEN_FORMAT);
        self.smooth_pipeline = pipeline(&self.device, &self.source_layout, source_wgsl, SURFACE_FORMAT);
    }

    pub fn set_image(&mut self, path: Option<&Path>) -> Result<(), String> {
        let image = match path {
            None => image::load_from_memory(GREAT_WAVE).expect("the bundled print decodes"),
            Some(path) => image::open(path).map_err(|e| format!("{}: {e}", path.display()))?,
        };
        (self.image_view, self.image_size) = upload_image(&self.device, &self.queue, &image.to_rgba8());
        Ok(())
    }

    /// Safety: `ns_view` must stay alive until the returned `Display` is dropped.
    pub unsafe fn create_display(
        &self,
        ns_view: NonNull<c_void>,
        size: [u32; 2],
        scale: f64,
        config: &Config,
    ) -> Display {
        let target = wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(RawDisplayHandle::AppKit(AppKitDisplayHandle::new())),
            raw_window_handle: RawWindowHandle::AppKit(AppKitWindowHandle::new(ns_view)),
        };
        let surface = unsafe { self.instance.create_surface_unsafe(target) }.expect("a Metal surface");
        let mut surface_config = surface
            .get_default_config(&self.adapter, size[0], size[1])
            .expect("the surface supports this adapter");
        assert!(
            surface
                .get_capabilities(&self.adapter)
                .formats
                .contains(&SURFACE_FORMAT),
            "Metal surfaces support {SURFACE_FORMAT:?}"
        );
        surface_config.format = SURFACE_FORMAT;
        surface_config.color_space = wgpu::SurfaceColorSpace::Srgb;
        surface_config.present_mode = wgpu::PresentMode::Fifo;
        surface_config.alpha_mode = wgpu::CompositeAlphaMode::Opaque;
        surface_config.desired_maximum_frame_latency = 1;
        surface.configure(&self.device, &surface_config);

        let frame_buffer = self.uniform_buffer(FRAME_UNIFORM_SIZE);
        let style_buffer = self.uniform_buffer(STYLE_UNIFORM_SIZE);
        let passes = self.passes(&frame_buffer, &style_buffer, size, scale, config);
        Display {
            surface,
            size,
            scale,
            frame_buffer,
            style_buffer,
            passes,
        }
    }

    pub fn restyle(&self, display: &mut Display, config: &Config) {
        display.passes = self.passes(
            &display.frame_buffer,
            &display.style_buffer,
            display.size,
            display.scale,
            config,
        );
    }

    fn passes(
        &self,
        frame_buffer: &wgpu::Buffer,
        style_buffer: &wgpu::Buffer,
        size: [u32; 2],
        scale: f64,
        config: &Config,
    ) -> Passes {
        let cell_height = (f64::from(config.cell_size) * scale).round() as u32;
        let atlas = glyphs::rasterize(&format!("{}{}", config.charset, config.ramp), cell_height);
        let grid = [size[0].div_ceil(atlas.cell_width), size[1].div_ceil(atlas.cell_height)];

        let atlas_view = self.texture(
            [atlas.cell_width * atlas.count, atlas.cell_height],
            wgpu::TextureFormat::R8Unorm,
            Some(&atlas.coverage),
        );
        let shapes_view = self.texture(
            [atlas.count * SUB, SUB],
            wgpu::TextureFormat::R8Unorm,
            Some(&atlas.shapes),
        );
        let samples_view = self.texture([grid[0] * SUB, grid[1] * SUB], OFFSCREEN_FORMAT, None);
        let matched_view = self.texture(grid, OFFSCREEN_FORMAT, None);

        self.queue
            .write_buffer(style_buffer, 0, &f32_bytes(&style_uniform(config, &atlas)));

        let source_bind_group = self.bind_group(
            &self.source_layout,
            frame_buffer,
            wgpu::BindingResource::TextureView(&self.image_view),
            wgpu::BindingResource::Sampler(&self.image_sampler),
        );
        let match_bind_group = self.bind_group(
            &self.style_layout,
            style_buffer,
            wgpu::BindingResource::TextureView(&samples_view),
            wgpu::BindingResource::TextureView(&shapes_view),
        );
        let compose_bind_group = self.bind_group(
            &self.style_layout,
            style_buffer,
            wgpu::BindingResource::TextureView(&matched_view),
            wgpu::BindingResource::TextureView(&atlas_view),
        );
        let sample_uv = if config.mode != Mode::Smooth {
            [
                atlas.cell_width as f32 / SUB as f32 / size[0] as f32,
                atlas.cell_height as f32 / SUB as f32 / size[1] as f32,
            ]
        } else {
            [1.0 / size[0] as f32, 1.0 / size[1] as f32]
        };
        Passes {
            characters: config.mode != Mode::Smooth,
            sample_uv,
            samples_view,
            matched_view,
            source_bind_group,
            match_bind_group,
            compose_bind_group,
        }
    }

    pub fn render(&self, display: &Display, time: f32) {
        let frame = match display.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            _ => return,
        };
        let frame_view = frame.texture.create_view(&Default::default());
        let encoder = self.encode(&display.passes, &display.frame_buffer, display.size, time, &frame_view);
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
    }

    pub fn render_still(&self, size: [u32; 2], scale: f64, config: &Config, time: f32) -> image::RgbaImage {
        let frame_buffer = self.uniform_buffer(FRAME_UNIFORM_SIZE);
        let style_buffer = self.uniform_buffer(STYLE_UNIFORM_SIZE);
        let passes = self.passes(&frame_buffer, &style_buffer, size, scale, config);
        let extent = wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        let target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SURFACE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let row_bytes = (size[0] * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row_bytes) * u64::from(size[1]),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self.encode(
            &passes,
            &frame_buffer,
            size,
            time,
            &target.create_view(&Default::default()),
        );
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row_bytes),
                    rows_per_image: None,
                },
            },
            extent,
        );
        self.queue.submit([encoder.finish()]);
        readback.map_async(wgpu::MapMode::Read, .., |result| {
            result.expect("the readback buffer maps")
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the GPU finishes the still");

        let bgra = readback.get_mapped_range(..).expect("the readback buffer is mapped");
        image::RgbaImage::from_fn(size[0], size[1], |x, y| {
            let i = (y * row_bytes + x * 4) as usize;
            image::Rgba([bgra[i + 2], bgra[i + 1], bgra[i], 255])
        })
    }

    fn encode(
        &self,
        passes: &Passes,
        frame_buffer: &wgpu::Buffer,
        size: [u32; 2],
        time: f32,
        target: &wgpu::TextureView,
    ) -> wgpu::CommandEncoder {
        let aspect = size[0] as f32 / size[1] as f32;
        let uniforms = [
            passes.sample_uv[0],
            passes.sample_uv[1],
            self.image_size[0],
            self.image_size[1],
            time,
            aspect,
            0.0,
            0.0,
        ];
        self.queue.write_buffer(frame_buffer, 0, &f32_bytes(&uniforms));
        let mut encoder = self.device.create_command_encoder(&Default::default());
        if passes.characters {
            draw(
                &mut encoder,
                &passes.samples_view,
                &self.source_pipeline,
                &passes.source_bind_group,
            );
            draw(
                &mut encoder,
                &passes.matched_view,
                &self.match_pipeline,
                &passes.match_bind_group,
            );
            draw(&mut encoder, target, &self.compose_pipeline, &passes.compose_bind_group);
        } else {
            draw(&mut encoder, target, &self.smooth_pipeline, &passes.source_bind_group);
        }
        encoder
    }

    fn uniform_buffer(&self, size: u64) -> wgpu::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn bind_group(
        &self,
        layout: &wgpu::BindGroupLayout,
        uniform: &wgpu::Buffer,
        first: wgpu::BindingResource,
        second: wgpu::BindingResource,
    ) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: first,
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: second,
                },
            ],
        })
    }

    fn texture(&self, size: [u32; 2], format: wgpu::TextureFormat, data: Option<&[u8]>) -> wgpu::TextureView {
        let extent = wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        let usage = match data {
            Some(_) => wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            None => wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        });
        if let Some(data) = data {
            let bytes_per_pixel = format.block_copy_size(None).expect("an uncompressed format");
            self.queue.write_texture(
                texture.as_image_copy(),
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size[0] * bytes_per_pixel),
                    rows_per_image: None,
                },
                extent,
            );
        }
        texture.create_view(&Default::default())
    }
}

fn style_uniform(config: &Config, atlas: &glyphs::GlyphAtlas) -> Vec<f32> {
    let (ink, use_source_color) = match &config.foreground {
        Ink::Source => (vec![[0.0; 3]; INK_LEVELS], 1.0),
        Ink::Gradient(stops) => {
            let levels = (0..INK_LEVELS).map(|level| color::gradient(stops, level as f32 / (INK_LEVELS - 1) as f32).0);
            (levels.collect(), 0.0)
        }
    };
    let background = config.background.0;
    let mut style = vec![
        atlas.cell_width as f32,
        atlas.cell_height as f32,
        config.charset.chars().count() as f32,
        use_source_color,
        background[0],
        background[1],
        background[2],
        if config.invert { 1.0 } else { 0.0 },
        config.density,
        config.brightness,
        config.ramp.chars().count() as f32,
        if config.mode == Mode::Dither { 1.0 } else { 0.0 },
        config.backdrop,
        0.0,
        0.0,
        0.0,
    ];
    style.extend(ink.iter().flat_map(|rgb| [rgb[0], rgb[1], rgb[2], 1.0]));
    style
}

fn draw(
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    bind_group: &wgpu::BindGroup,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind_group, &[]);
    pass.draw(0..3, 0..1);
}

fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    wgsl: &str,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(wgsl.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        bind_group_layouts: &[Some(layout)],
        ..Default::default()
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(format.into())],
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn bind_group_layout(device: &wgpu::Device, entries: &[wgpu::BindGroupLayoutEntry]) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries })
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn texture_entry(binding: u32, filterable: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn upload_image(device: &wgpu::Device, queue: &wgpu::Queue, image: &image::RgbaImage) -> (wgpu::TextureView, [f32; 2]) {
    let extent = wgpu::Extent3d {
        width: image.width(),
        height: image.height(),
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        image,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * image.width()),
            rows_per_image: None,
        },
        extent,
    );
    (
        texture.create_view(&Default::default()),
        [image.width() as f32, image.height() as f32],
    )
}

fn f32_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_ne_bytes()).collect()
}
