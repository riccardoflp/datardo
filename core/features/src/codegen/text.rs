//! Ported from `src/features/codegen/text.ts`
//! The text of the interface of the codegen area, word for word as its cards write it (R10.1).

/// *Code*
pub const SECTION: &str = "Code";

/// The texts of `titles`.
pub mod titles {
    use datardo_shared::text_units::group_thousands;

    /// *find*
    pub const FIND: &str = "find";

    /// `aggregate (${groupThousands(stages)} ${stages === 1 ? 'stage' : 'stages'})`
    #[must_use]
    pub fn aggregate(stages: f64) -> String {
        format!("aggregate ({} {})", group_thousands(stages), if stages == 1.0 { "stage" } else { "stages" })
    }

    /// `${type} chart`
    #[must_use]
    pub fn chart(type_: &str) -> String {
        format!("{type_} chart")
    }
}

/// `Invalid query: ${reason}`
#[must_use]
pub fn invalid(reason: &str) -> String {
    format!("Invalid query: {reason}")
}

/// *Filter must be an object*
pub const FILTER_NOT_OBJECT: &str = "Filter must be an object";

/// *Project must be an object*
pub const PROJECT_NOT_OBJECT: &str = "Project must be an object";

/// *Sort must be an object*
pub const SORT_NOT_OBJECT: &str = "Sort must be an object";

/// *Collation must be an object*
pub const COLLATION_NOT_OBJECT: &str = "Collation must be an object";

/// *Copy code*
pub const COPY_PLAN: &str = "Copy code";

/// `copy the ${language} code of ${collection} to the clipboard`
#[must_use]
pub fn copy_step(language: &str, collection: &str) -> String {
    format!("copy the {language} code of {collection} to the clipboard")
}

/// *Copied to the clipboard*
pub const COPIED: &str = "Copied to the clipboard";

/// The texts of `show`.
pub mod show {
    /// `Show the Code section of ${collection}`
    #[must_use]
    pub fn plan(collection: &str) -> String {
        format!("Show the Code section of {collection}")
    }

    /// `show the Code section of ${collection}`
    #[must_use]
    pub fn step(collection: &str) -> String {
        format!("show the Code section of {collection}")
    }
}

/// *Nothing is written to a deployment, so nothing is recorded.*
pub const NOTHING_RECORDED: &str = "Nothing is written to a deployment, so nothing is recorded.";

/// The texts of `commands`.
pub mod commands {
    /// *Code*
    pub const SHOW: &str = "Code";

    /// *Copy code*
    pub const COPY: &str = "Copy code";
}
