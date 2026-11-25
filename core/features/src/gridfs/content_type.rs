//! Ported from `src/features/gridfs/content-type.ts`
//! Feature: gridfs.content-type — the content type of a file name: the type an upload writes in the metadata, and the
//! type a preview assumes when the files document has none. The extension is what follows the last dot of the name,
//! whatever its case; a name without a dot, one that only starts with a dot, and an extension that is not in the table
//! have no type. Ported from Mongoster's `MIME` and `contentTypeOf`.

/// The types by extension, as the card's table lists them.
const TYPES: [(&str, &str); 28] = [
    ("txt", "text/plain"),
    ("log", "text/plain"),
    ("ts", "text/plain"),
    ("md", "text/markdown"),
    ("csv", "text/csv"),
    ("html", "text/html"),
    ("htm", "text/html"),
    ("css", "text/css"),
    ("js", "text/javascript"),
    ("mjs", "text/javascript"),
    ("json", "application/json"),
    ("xml", "application/xml"),
    ("yaml", "application/yaml"),
    ("yml", "application/yaml"),
    ("svg", "image/svg+xml"),
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("bmp", "image/bmp"),
    ("ico", "image/x-icon"),
    ("pdf", "application/pdf"),
    ("zip", "application/zip"),
    ("gz", "application/gzip"),
    ("mp3", "audio/mpeg"),
    ("mp4", "video/mp4"),
    ("wav", "audio/wav"),
];

/// The extension of a name, in lower case, without its dot: `png` of `logo.PNG`; `None` when it has none.
#[must_use]
pub fn extension_of(filename: &str) -> Option<String> {
    let dot = filename.rfind('.')?;
    if dot == 0 || dot == filename.len() - 1 {
        return None;
    }
    filename.get(dot + 1..).map(str::to_lowercase)
}

/// Feature: gridfs.content-type — the type of a file name: `image/png` for `logo.PNG`; `None` for none.
#[must_use]
pub fn content_type_of(filename: &str) -> Option<&'static str> {
    let extension = extension_of(filename)?;
    TYPES.iter().find(|(each, _)| *each == extension).map(|(_, kind)| *kind)
}

#[cfg(test)]
mod tests {
    mod gridfs_content_type {
        use super::super::*;

        #[test]
        fn gives_each_name_its_type() {
            let cases = [
                ("a.txt", "text/plain"),
                ("a.log", "text/plain"),
                ("a.ts", "text/plain"),
                ("a.md", "text/markdown"),
                ("a.csv", "text/csv"),
                ("a.html", "text/html"),
                ("a.htm", "text/html"),
                ("a.css", "text/css"),
                ("a.js", "text/javascript"),
                ("a.mjs", "text/javascript"),
                ("a.json", "application/json"),
                ("a.xml", "application/xml"),
                ("a.yaml", "application/yaml"),
                ("a.yml", "application/yaml"),
                ("a.svg", "image/svg+xml"),
                ("a.png", "image/png"),
                ("a.jpg", "image/jpeg"),
                ("a.jpeg", "image/jpeg"),
                ("a.gif", "image/gif"),
                ("a.webp", "image/webp"),
                ("a.bmp", "image/bmp"),
                ("a.ico", "image/x-icon"),
                ("a.pdf", "application/pdf"),
                ("a.zip", "application/zip"),
                ("a.gz", "application/gzip"),
                ("a.mp3", "audio/mpeg"),
                ("a.mp4", "video/mp4"),
                ("a.wav", "audio/wav"),
                ("logo.PNG", "image/png"),
                ("backup.tar.gz", "application/gzip"),
            ];
            for (name, kind) in cases {
                assert_eq!(content_type_of(name), Some(kind), "{name}");
            }
            for name in ["Makefile", ".gitignore", "photo.heic", "constructor.toString"] {
                assert_eq!(content_type_of(name), None, "{name}");
            }
        }
    }
}
