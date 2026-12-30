//! The [`hudhook`](crate) overlay rendering engine.
mod backend;
pub(crate) mod msg_filter;
mod pipeline;

use desert_render::Frame;
use windows::core::Result;

use crate::RenderContext;

pub(crate) trait RenderEngine: RenderContext {
    type RenderTarget;

    fn render(&mut self, frame: &Frame, render_target: Self::RenderTarget) -> Result<()>;

    fn wait_idle(&mut self) -> Result<()> {
        Ok(())
    }
}
pub(crate) use backend::dx12::D3D12RenderEngine;
pub(crate) use pipeline::Pipeline;
