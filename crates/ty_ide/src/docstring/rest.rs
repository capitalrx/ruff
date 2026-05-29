use ruff_python_trivia::leading_indentation;
use ruff_source_file::UniversalNewlines;

pub(super) struct Parser<'a> {
    docstring: &'a str,
}

impl<'a> Parser<'a> {
    pub(super) const fn new(docstring: &'a str) -> Self {
        Self { docstring }
    }

    pub(super) fn parameter_documentation(&self) -> Vec<ParameterDocumentation> {
        let mut parameters = Vec::new();
        let mut lines = self.docstring.universal_newlines().peekable();

        while let Some(line) = lines.next() {
            let Some(field) = FieldStart::parse(line.as_str()) else {
                continue;
            };

            let FieldKind::Parameter { name } = field.kind else {
                continue;
            };

            let mut description_lines = vec![field.body];

            while let Some(line) = lines.peek() {
                let line = line.as_str();
                if FieldStart::parse(line).is_some() {
                    break;
                }

                let trimmed = line.trim();
                if trimmed.is_empty() {
                    description_lines.push(String::new());
                    lines.next();
                    continue;
                }

                if FieldStart::indentation(line) > field.indent {
                    description_lines.push(trimmed.to_string());
                    lines.next();
                } else {
                    break;
                }
            }

            let description = description_lines.join("\n").trim().to_string();
            if !description.is_empty() {
                parameters.push(ParameterDocumentation { name, description });
            }
        }

        parameters
    }
}

pub(super) struct ParameterDocumentation {
    pub(super) name: String,
    pub(super) description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FieldStart {
    indent: usize,
    kind: FieldKind,
    body: String,
}

impl FieldStart {
    fn parse(line: &str) -> Option<Self> {
        let trimmed = line.trim_start();
        let after_opening_colon = trimmed.strip_prefix(':')?;
        let (name_and_argument, body) = after_opening_colon.split_once(':')?;
        let name_and_argument = name_and_argument.trim();
        if name_and_argument.is_empty() {
            return None;
        }

        let name_end = name_and_argument
            .find(char::is_whitespace)
            .unwrap_or(name_and_argument.len());
        let name = &name_and_argument[..name_end];
        let argument = name_and_argument[name_end..].trim();
        let kind = FieldKind::parse(name, argument);

        Some(Self {
            indent: Self::indentation(line),
            kind,
            body: body.trim_start().to_string(),
        })
    }

    fn indentation(line: &str) -> usize {
        leading_indentation(line).len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FieldKind {
    Parameter { name: String },
    Other,
}

impl FieldKind {
    fn parse(name: &str, argument: &str) -> Self {
        match name {
            "param" | "parameter" | "arg" | "argument" | "key" | "keyword" => {
                Self::parse_parameter_argument(argument)
                    .map(|name| Self::Parameter { name })
                    .unwrap_or(Self::Other)
            }
            _ => Self::Other,
        }
    }

    fn parse_parameter_argument(argument: &str) -> Option<String> {
        let argument = argument.trim();
        if argument.is_empty() {
            return None;
        }

        let name_start = argument
            .char_indices()
            .rev()
            .find_map(|(index, char)| char.is_whitespace().then_some(index + char.len_utf8()));

        if let Some(name_start) = name_start {
            let name = argument[name_start..].trim();
            if name.is_empty() {
                return None;
            }

            Some(Self::normalize_parameter_name(name))
        } else {
            Some(Self::normalize_parameter_name(argument))
        }
    }

    fn normalize_parameter_name(name: &str) -> String {
        name.trim().trim_start_matches('*').to_string()
    }
}
