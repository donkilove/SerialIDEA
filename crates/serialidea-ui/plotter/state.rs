use serialidea_core::plotter::{PlotProtocol, PlotSeries};

#[derive(Default)]
pub struct Trace {
    pub series: PlotSeries,
    pub frozen: Option<PlotSeries>,
    pub epoch: u64,
    pub protocol: PlotProtocol,
    pub hidden: Vec<usize>,
    pub zoom: usize,
    pub cursor: Option<f32>,
}
impl Trace {
    pub fn visible(&self) -> &PlotSeries {
        self.frozen.as_ref().unwrap_or(&self.series)
    }
}
