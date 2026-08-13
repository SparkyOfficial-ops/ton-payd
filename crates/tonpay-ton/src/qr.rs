use qrcode::render::svg;
use qrcode::QrCode;

use crate::TonError;

/// Renders a crisp, self-contained SVG QR code for a `ton://transfer/...` URI without native deps.
pub fn render_qr_svg(content: &str) -> Result<String, TonError> {
    let code = QrCode::new(content.as_bytes())
        .map_err(|e| TonError::InvalidMessage(format!("QR generation failed: {e}")))?;
    let svg_str = code
        .render()
        .min_dimensions(240, 240)
        .dark_color(svg::Color("#0f172a"))
        .light_color(svg::Color("#ffffff"))
        .quiet_zone(true)
        .build();
    Ok(svg_str)
}
