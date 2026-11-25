//! Facts about Datardo itself that several areas need. Ported from `src/shared/product.ts`.

use serde::Serialize;

/// What is known of where Datardo lives.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub struct Product {
    /// The address of Datardo's repository on GitHub (D48), or `None` in a build that has none: the links and the
    /// check for a newer version that need it are then not offered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<&'static str>,
}

/// Datardo.
pub const PRODUCT: Product = Product { repository: Some("https://github.com/riccardoflp/datardo") };
