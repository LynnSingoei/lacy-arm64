use std::path::{Path, PathBuf};

use crate::{
    directory::{sub_directories, Directory},
    query_part::QueryPart,
};

#[derive(Debug)]
pub struct Query {
    query: String,
    parts: Vec<QueryPart>,
}

impl From<String> for Query {
    fn from(query: String) -> Self {
        let mut enhanced_query = query.trim().replace("  ", " ");
        if enhanced_query.trim().is_empty() {
            return Query {
                query,
                parts: vec![],
            };
        }
        #[cfg(windows)]
        let windows_root = take_windows_root(&mut enhanced_query);
        #[cfg(windows)]
        {
            enhanced_query = enhanced_query.replace('\\', "/");
        }
        if enhanced_query.starts_with('/') {
            enhanced_query = format!("##ROOT## {}", enhanced_query.strip_prefix("/").unwrap());
        }
        if enhanced_query.ends_with('/') {
            enhanced_query = enhanced_query.strip_suffix("/").unwrap().to_string();
        }
        enhanced_query = enhanced_query
            .replace(" / ", " ##ROOT## ")
            .replace(' ', "/")
            .replace("//", "/");

        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut query_parts: Vec<QueryPart> = if enhanced_query.is_empty() {
            vec![]
        } else {
            enhanced_query
                .split('/')
                .map(|part| {
                    if part == "##ROOT##" {
                        return QueryPart::Root;
                    }
                    QueryPart::from(part)
                })
                .collect()
        };

        #[cfg(windows)]
        if let Some(root) = windows_root {
            query_parts.insert(0, QueryPart::WindowsRoot(root));
        }

        Self {
            query,
            parts: query_parts,
        }
    }
}

#[cfg(windows)]
fn take_windows_root(query: &mut String) -> Option<PathBuf> {
    let mut chars = query.chars();
    let drive = chars.next()?;
    if drive.is_ascii_alphabetic()
        && chars.next() == Some(':')
        && matches!(chars.next(), Some('\\' | '/'))
    {
        let root = PathBuf::from(format!("{}:\\", drive.to_ascii_uppercase()));
        *query = query[3..].trim_start_matches(['\\', '/']).to_string();
        return Some(root);
    }

    if query.starts_with(r"\\") || query.starts_with("//") {
        let normalized = query.replace('/', r"\");
        let mut parts = normalized.trim_start_matches('\\').split('\\');
        let (Some(server), Some(share)) = (parts.next(), parts.next()) else {
            return None;
        };
        if server.is_empty() || share.is_empty() {
            return None;
        }
        let root = PathBuf::from(format!(r"\\{}\{}\", server, share));
        *query = parts.collect::<Vec<_>>().join("/");
        return Some(root);
    }

    None
}

impl Query {
    pub fn results(&self, cwd: &Path) -> Vec<PathBuf> {
        #[cfg(windows)]
        if let Some(local_query) = self.local_query_if_windows_root_missing(cwd) {
            return Query::from(local_query).results(cwd);
        }

        let Some(start_dir) = Directory::try_from(cwd).ok() else {
            return vec![];
        };
        let mut directories = vec![start_dir];
        for part in self.parts() {
            directories = part.matching_directories(&directories);
        }

        directories
            .iter()
            .map(|dir| dir.location().clone())
            .collect()
    }

    pub fn completions(&self, cwd: &Path) -> Vec<PathBuf> {
        if self.query.trim().is_empty() {
            return sub_directories(cwd, 0)
                .iter()
                .map(|dir| dir.location().clone())
                .collect();
        }
        if self.query.ends_with(' ') {
            return self
                .results(cwd)
                .iter()
                .flat_map(|dir| sub_directories(dir, 0))
                .map(|dir| dir.location().clone())
                .collect();
        }
        if let QueryPart::Text(_) = &self.parts.last().unwrap_or(&QueryPart::Root) {
            return self.results(cwd);
        }
        vec![]
    }

    pub fn parts(&self) -> &Vec<QueryPart> {
        &self.parts
    }

    #[cfg(windows)]
    fn local_query_if_windows_root_missing(&self, cwd: &Path) -> Option<String> {
        let trimmed = self.query.trim();
        if !(trimmed.starts_with('/') || trimmed.starts_with('\\'))
            || trimmed.starts_with("//")
            || trimmed.starts_with(r"\\")
            || trimmed == "/"
            || trimmed == r"\"
        {
            return None;
        }

        let relative_query = trimmed.trim_start_matches(['/', '\\']);
        let drive_root = cwd.ancestors().last()?;
        if drive_root.join(relative_query).is_dir() {
            return None;
        }

        Some(relative_query.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // TODO: optimize this by smart removing parts before
    // parts like .., / or ~
    #[test]
    #[should_panic]
    fn test_smart_query_creation_tilde() {
        assert_eq!(
            &vec![QueryPart::Tilde],
            Query::from(String::from("hello world ~")).parts()
        );
        assert_eq!(
            &vec![QueryPart::Tilde],
            Query::from(String::from("hello world ~ ~")).parts()
        );
        assert_eq!(
            &vec![QueryPart::Tilde, QueryPart::Text(String::from("hello"))],
            Query::from(String::from("hello world ~ hello")).parts()
        );
    }

    #[test]
    #[should_panic]
    fn test_smart_query_creation_root() {
        assert_eq!(
            &vec![QueryPart::Root],
            Query::from(String::from("hello /")).parts()
        );
        assert_eq!(
            &vec![QueryPart::Root],
            Query::from(String::from("hello / /")).parts()
        );
        assert_eq!(
            &vec![QueryPart::Root],
            Query::from(String::from("/ hello /")).parts()
        );
        assert_eq!(
            &vec![QueryPart::Root],
            Query::from(String::from("/")).parts()
        );
    }

    #[test]
    #[should_panic]
    fn test_smart_query_creation_back() {
        assert_eq!(
            &vec![QueryPart::Root],
            Query::from(String::from("/ hello world ...")).parts()
        );
        assert_eq!(
            &vec![QueryPart::Root],
            Query::from(String::from("/ ...")).parts()
        );
        assert_eq!(
            &vec![QueryPart::Tilde],
            Query::from(String::from("~ ..")).parts()
        );
    }

    #[cfg(windows)]
    #[test]
    fn test_windows_query_creation() {
        assert_eq!(
            &vec![
                QueryPart::Text(String::from("foo")),
                QueryPart::Text(String::from("bar")),
            ],
            Query::from(String::from(r"foo\bar")).parts()
        );
        assert_eq!(
            Query::from(String::from("foo bar")).parts(),
            Query::from(String::from("foo/bar")).parts()
        );
        assert_eq!(
            &vec![
                QueryPart::WindowsRoot(PathBuf::from(r"C:\")),
                QueryPart::Text(String::from("Users")),
                QueryPart::Text(String::from("name")),
            ],
            Query::from(String::from(r"C:\Users\name")).parts()
        );
        assert_eq!(
            &vec![
                QueryPart::WindowsRoot(PathBuf::from(r"\\server\share\")),
                QueryPart::Text(String::from("folder")),
            ],
            Query::from(String::from(r"\\server\share\folder")).parts()
        );
    }
}
