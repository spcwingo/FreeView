mod dwg;
mod ecw;
#[cfg(any(all(windows, feature = "legacy-export"), test))]
mod legacy;
#[cfg(feature = "mrsid")]
mod mrsid;
mod pcx;
mod qoi;
mod simple;

pub use dwg::DwgCodec;
pub use ecw::EcwCodec;
#[cfg(feature = "mrsid")]
pub use mrsid::MrsidCodec;
pub use pcx::PcxCodec;
pub use qoi::QoiCodec;
pub use simple::{WbmpCodec, XbmCodec, XpmCodec};

use fv_plugin_api::Codec;

#[cfg(all(windows, feature = "legacy-export"))]
fv_plugin_api::export_get_plugin_info!("PCX QOI XBM XPM WBMP ECW SID DWG");

pub fn codecs() -> Vec<Box<dyn Codec>> {
    #[cfg_attr(not(feature = "mrsid"), allow(unused_mut))]
    let mut codecs: Vec<Box<dyn Codec>> = vec![
        Box::new(DwgCodec),
        Box::new(EcwCodec),
        Box::new(PcxCodec),
        Box::new(QoiCodec),
        Box::new(XbmCodec),
        Box::new(XpmCodec),
        Box::new(WbmpCodec),
        #[cfg(feature = "mrsid")]
        Box::new(MrsidCodec),
    ];
    codecs
}