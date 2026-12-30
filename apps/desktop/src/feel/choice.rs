// A choice in the settings file, whose first value is the default. What this version doesn't know becomes that one.
macro_rules! choice {
    ($name:ident { $first:ident = $first_id:literal, $first_label:expr; $($variant:ident = $id:literal, $label:expr;)* }) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        #[serde(from = "String", into = "String")]
        pub enum $name {
            #[default]
            $first,
            $($variant,)*
        }

        impl $name {
            pub const ALL: &[Self] = &[Self::$first, $(Self::$variant,)*];

            pub fn name(self) -> &'static str {
                match self { Self::$first => $first_label, $(Self::$variant => $label,)* }
            }

            fn id(self) -> &'static str {
                match self { Self::$first => $first_id, $(Self::$variant => $id,)* }
            }
        }

        impl From<String> for $name {
            fn from(id: String) -> Self {
                Self::ALL.iter().copied().find(|choice| choice.id() == id).unwrap_or_default()
            }
        }

        impl From<$name> for String {
            fn from(choice: $name) -> Self {
                choice.id().to_owned()
            }
        }
    };
}

pub(super) use choice;
