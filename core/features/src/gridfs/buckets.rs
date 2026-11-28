//! Feature: gridfs.buckets — which collections of a database make a bucket, for the tree: a name `X` is a bucket when
//! the database has both `X.files` and `X.chunks`; the buckets are sorted by name.
//!
//! Ported from `src/features/gridfs/buckets.ts`, which `src/shared/gridfs.ts` gave Mongoster's `bucketNames`.

use crate::tree::types::compare_names;
use std::collections::HashSet;

/// The buckets of a database: the names `X` for which both `X.files` and `X.chunks` are listed, sorted by name.
#[must_use]
pub fn bucket_names(names: &[String]) -> Vec<String> {
    let all: HashSet<&str> = names.iter().map(String::as_str).collect();
    let mut buckets: Vec<String> = names
        .iter()
        .filter_map(|name| name.strip_suffix(".files"))
        .filter(|bucket| all.contains(format!("{bucket}.chunks").as_str()))
        .map(str::to_owned)
        .collect();
    buckets.sort_by(|one, other| compare_names(one, other));
    buckets
}

#[cfg(test)]
mod tests {
    use super::*;

    mod gridfs_buckets {
        use super::*;

        fn buckets(names: &[&str]) -> Vec<String> {
            bucket_names(&names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>())
        }

        #[test]
        fn finds_the_buckets_of_names_with_both_x_files_and_x_chunks_sorted_by_name() {
            assert_eq!(buckets(&["orders", "fs.files", "fs.chunks"]), ["fs"]);
            assert_eq!(buckets(&["photos.files", "photos.chunks", "fs.chunks", "fs.files"]), ["fs", "photos"]);
            assert_eq!(buckets(&["media.thumbs.files", "media.thumbs.chunks"]), ["media.thumbs"]);
            assert!(buckets(&["fs.files"]).is_empty());
            assert!(buckets(&["fs.chunks", "files", "chunks"]).is_empty());
        }
    }
}
