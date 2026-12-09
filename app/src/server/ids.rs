#[allow(unused_imports)]
pub use cloud_objects::ids::{FolderId, ParseServerIdError};

#[macro_export]
macro_rules! server_id_traits {
    ($t:ty, $prefix:literal) => {
        #[cfg(test)]
        impl From<i64> for $t {
            fn from(id: i64) -> Self {
                Self(id.into())
            }
        }

        impl From<String> for $t {
            fn from(id: String) -> Self {
                Self($cloud_objects::ids::ServerId::from_string_lossy(id))
            }
        }

        impl From<$t> for String {
            fn from(id: $t) -> String {
                id.0.into()
            }
        }

        impl std::fmt::Display for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> Result<(), std::fmt::Error> {
                write!(f, "{}", self.0)
            }
        }

        impl From<$t> for $cloud_objects::ids::ServerId {
            fn from(id: $t) -> Self {
                id.0
            }
        }

        impl $cloud_objects::ids::HashableId for $t {
            fn to_hash(&self) -> String {
                format!("{}-{}", $prefix, self)
            }

            fn from_hash(hash: &str) -> Option<$t> {
                hash.strip_prefix(&format!("{}-", $prefix))
                    .map(|s| s.to_string().into())
            }
        }

        impl From<$cloud_objects::ids::ServerId> for $t {
            fn from(id: $cloud_objects::ids::ServerId) -> Self {
                Self(id)
            }
        }

        impl $cloud_objects::ids::ToServerId for $t {
            fn to_server_id(&self) -> $cloud_objects::ids::ServerId {
                self.0
            }
        }
    };
}

#[cfg(test)]
#[path = "ids_tests.rs"]
mod tests;
