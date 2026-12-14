use rust_embed::Embed;

/// Embeds the lightweight Hosted Checkout (`/pay/{id}`) and Admin Console (`/ui`) assets directly
/// into the `ton-payd` static binary.
#[derive(Embed)]
#[folder = "../../web"]
pub struct WebAssets;
