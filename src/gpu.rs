//! Share a single DX12 instance between device selection and Slint.
//! Keep Slint's composition swapchain defaults for transparent Mica windows.
use slint::wgpu_30::{wgpu, WGPUConfiguration, WGPUSettings};

thread_local! {
    static DEVICE: std::cell::OnceCell<wgpu::Device> = const { std::cell::OnceCell::new() };
}

/// Reap completed submissions without waiting on a fence in the UI thread.
pub fn collect(stage: &str) {
    DEVICE.with(|cell| {
        let Some(device) = cell.get() else { return };
        let _ = device.poll(wgpu::PollType::Poll);
        if crate::perf::enabled() {
            if let Some(report) = device.generate_allocator_report() {
                crate::logging::info(&format!(
                    "gpu_memory {stage} live={} reserved={}",
                    report.total_allocated_bytes, report.total_reserved_bytes
                ));
            }
        }
    });
}

pub fn select() -> anyhow::Result<()> {
    let _span = crate::perf::span("dx12_init");
    let settings = WGPUSettings::default();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12,
        flags: settings.instance_flags,
        backend_options: settings.backend_options,
        memory_budget_thresholds: settings.instance_memory_budget_thresholds,
        display: None,
    });
    let adapter = pollster::block_on(wgpu::util::initialize_adapter_from_env_or_default(
        &instance, None,
    ))?;
    let info = adapter.get_info();
    anyhow::ensure!(
        info.device_type != wgpu::DeviceType::Cpu || std::env::var_os("SLINT_WGPU_CPU").is_some(),
        "No hardware DX12 adapter"
    );
    // FemtoVG uses ordinary uniform buffers and textures. Avoid enabling every
    // optional hardware feature and requesting the adapter's maximum limits.
    // DX12 reserves this entire descriptor heap at device creation. The
    // virtualized list only keeps a small subset of images bound at once.
    let mut limits = wgpu::Limits::default().using_resolution(adapter.limits());
    limits.max_non_sampler_bindings = 8_192;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("Arpeggio"),
        required_limits: limits,
        // Small window, bounded image grid. Avoid growing the retained
        // allocation blocks to 64 MiB after browsing a few pages.
        memory_hints: wgpu::MemoryHints::Manual {
            suballocated_device_memory_block_size: (2 << 20)..(4 << 20),
        },
        ..Default::default()
    }))?;
    slint::BackendSelector::new()
        .renderer_name("femtovg-wgpu".into())
        .require_wgpu_30(WGPUConfiguration::Manual {
            instance,
            adapter,
            device: device.clone(),
            queue,
        })
        .select()?;
    DEVICE.with(|cell| {
        let _ = cell.set(device);
    });
    Ok(())
}
