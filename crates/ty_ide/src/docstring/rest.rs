use std::borrow::Cow;
use std::collections::HashMap;

use ruff_python_trivia::leading_indentation;
use ruff_source_file::UniversalNewlines;

use super::markdown;

pub(super) struct Parser<'a> {
    docstring: &'a str,
}

impl<'a> Parser<'a> {
    pub(super) const fn new(docstring: &'a str) -> Self {
        Self { docstring }
    }

    pub(super) fn parameter_documentation(&self) -> Vec<ParameterDocumentation> {
        let mut parameters = Vec::new();

        for field_list in FieldList::parse_all(self.docstring) {
            for field in field_list.fields {
                if let Field::Parameter(parameter) = field
                    && !parameter.description.is_empty()
                {
                    parameters.push(ParameterDocumentation {
                        name: parameter.name,
                        description: parameter.description,
                    });
                }
            }
        }

        parameters
    }
}

pub(super) struct Formatter<'a> {
    docstring: &'a str,
}

impl<'a> Formatter<'a> {
    pub(super) const fn new(docstring: &'a str) -> Self {
        Self { docstring }
    }

    pub(super) fn render_field_lists(&self) -> Cow<'a, str> {
        let docstring = self.docstring;
        let lines = docstring.lines().collect::<Vec<_>>();
        let mut rendered: Option<Vec<String>> = None;
        let mut markdown_fence: Option<String> = None;
        let mut in_doctest = false;
        let mut index = 0;

        while index < lines.len() {
            let line = lines[index];
            if let Some(fence) = &markdown_fence {
                if let Some(rendered) = &mut rendered {
                    rendered.push(line.to_string());
                }
                if markdown::closes_fence(line, fence) {
                    markdown_fence = None;
                }
                index += 1;
            } else if in_doctest {
                if let Some(rendered) = &mut rendered {
                    rendered.push(line.to_string());
                }
                if line.trim_start_matches(' ').is_empty() {
                    in_doctest = false;
                }
                index += 1;
            } else if line.trim_start_matches(' ').starts_with(">>>") {
                if let Some(rendered) = &mut rendered {
                    rendered.push(line.to_string());
                }
                in_doctest = true;
                index += 1;
            } else if let Some(fence) = markdown::fence_start(line) {
                if let Some(rendered) = &mut rendered {
                    rendered.push(line.to_string());
                }
                markdown_fence = Some(fence.to_string());
                index += 1;
            } else if FieldStart::indentation(line) == 0 && FieldStart::parse(line).is_some() {
                let (field_list, next_index) = FieldList::parse(&lines, index);
                if let Some(field_list_markdown) = Self::render_field_list(&field_list) {
                    let rendered = rendered.get_or_insert_with(|| {
                        let mut rendered = Vec::with_capacity(lines.len());
                        rendered.extend(lines[..index].iter().map(|line| (*line).to_string()));
                        rendered
                    });
                    rendered.push(field_list_markdown);
                } else if let Some(rendered) = &mut rendered {
                    rendered.extend(
                        lines[index..next_index]
                            .iter()
                            .map(|line| (*line).to_string()),
                    );
                }
                index = next_index;
            } else {
                if let Some(rendered) = &mut rendered {
                    rendered.push(line.to_string());
                }
                index += 1;
            }
        }

        if let Some(rendered) = rendered {
            Cow::Owned(rendered.join("\n"))
        } else {
            Cow::Borrowed(docstring)
        }
    }

    fn render_field_list(field_list: &FieldList) -> Option<String> {
        let parameters = field_list
            .fields
            .iter()
            .filter_map(|field| match field {
                Field::Parameter(parameter) => Some(parameter),
                _ => None,
            })
            .collect::<Vec<_>>();

        let returns = field_list
            .fields
            .iter()
            .filter_map(|field| match field {
                Field::Returns(returns) => Some(returns),
                _ => None,
            })
            .collect::<Vec<_>>();

        let return_type = field_list.fields.iter().find_map(|field| match field {
            Field::ReturnType(return_type) => Some(return_type.ty.as_str()),
            _ => None,
        });

        let raises = field_list
            .fields
            .iter()
            .filter_map(|field| match field {
                Field::Raises(raises) => Some(raises),
                _ => None,
            })
            .collect::<Vec<_>>();

        let has_rendered_fields = !parameters.is_empty()
            || !returns.is_empty()
            || return_type.is_some()
            || !raises.is_empty();

        if !has_rendered_fields {
            return None;
        }

        let mut output = String::new();
        if !parameters.is_empty() {
            output.push_str("## Parameters\n");
            let parameter_types = Self::parameter_types(field_list);
            for parameter in parameters {
                let ty = parameter
                    .ty
                    .as_deref()
                    .or_else(|| parameter_types.get(parameter.name.as_str()).copied());
                output.push_str(&Self::render_field_entry(
                    Some(parameter.name.as_str()),
                    ty,
                    parameter.description.as_str(),
                ));
                output.push('\n');
            }
            output.pop();
        }

        if !returns.is_empty() || return_type.is_some() {
            if !output.is_empty() {
                output.push_str("\n\n");
            }
            output.push_str("## Returns\n");
            if returns.is_empty() {
                output.push_str(&Self::render_field_entry(None, return_type, ""));
            } else {
                for returns in returns {
                    output.push_str(&Self::render_field_entry(
                        returns.name.as_deref(),
                        return_type,
                        returns.description.as_str(),
                    ));
                    output.push('\n');
                }
                output.pop();
            }
        }

        if !raises.is_empty() {
            if !output.is_empty() {
                output.push_str("\n\n");
            }
            output.push_str("## Raises\n");
            for raises in raises {
                output.push_str(&Self::render_field_entry(
                    raises.exception.as_deref(),
                    None,
                    raises.description.as_str(),
                ));
                output.push('\n');
            }
            output.pop();
        }

        let raw_fields = Self::raw_fields_to_preserve(field_list);
        if !raw_fields.is_empty() {
            if !output.is_empty() {
                output.push_str("\n\n");
            }
            output.push_str(&raw_fields.join("\n"));
        }

        Some(output)
    }

    fn parameter_types(field_list: &FieldList) -> HashMap<&str, &str> {
        let mut parameter_types = HashMap::new();
        for field in &field_list.fields {
            if let Field::ParameterType(parameter_type) = field
                && !parameter_type.ty.is_empty()
            {
                parameter_types
                    .entry(parameter_type.name.as_str())
                    .or_insert(parameter_type.ty.as_str());
            }
        }
        parameter_types
    }

    fn raw_fields_to_preserve(field_list: &FieldList) -> Vec<String> {
        let parameter_names = field_list
            .fields
            .iter()
            .filter_map(|field| match field {
                Field::Parameter(parameter) => Some(parameter.name.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();

        field_list
            .fields
            .iter()
            .filter_map(|field| match field {
                Field::ParameterType(parameter_type)
                    if !parameter_names.contains(&parameter_type.name.as_str()) =>
                {
                    Some(parameter_type.raw.clone())
                }
                Field::Unsupported(unsupported) => Some(unsupported.raw.clone()),
                _ => None,
            })
            .collect()
    }

    fn render_field_entry(name: Option<&str>, ty: Option<&str>, description: &str) -> String {
        let mut entry = String::new();
        if let Some(name) = name {
            entry.push('`');
            entry.push_str(name);
            entry.push('`');
        }

        if let Some(ty) = ty
            && !ty.is_empty()
        {
            if !entry.is_empty() {
                entry.push(' ');
            }
            entry.push('(');
            entry.push('`');
            entry.push_str(ty);
            entry.push('`');
            entry.push(')');
        }

        if !description.is_empty() {
            if !entry.is_empty() {
                entry.push_str(": ");
            }
            entry.push_str(&description.replace('\n', "\n    "));
        }

        entry
    }
}

pub(super) struct ParameterDocumentation {
    pub(super) name: String,
    pub(super) description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FieldList {
    fields: Vec<Field>,
}

impl FieldList {
    fn parse_all(docstring: &str) -> Vec<Self> {
        let lines: Vec<&str> = docstring
            .universal_newlines()
            .map(|line| line.as_str())
            .collect();
        let mut field_lists = Vec::new();
        let mut index = 0;

        while index < lines.len() {
            if FieldStart::parse(lines[index]).is_some() {
                let (field_list, next_index) = Self::parse(&lines, index);
                if !field_list.fields.is_empty() {
                    field_lists.push(field_list);
                }
                index = next_index;
            } else {
                index += 1;
            }
        }

        field_lists
    }

    fn parse(lines: &[&str], start: usize) -> (Self, usize) {
        let mut fields = Vec::new();
        let mut current: Option<FieldBuilder> = None;
        let mut index = start;

        while let Some(line) = lines.get(index) {
            if let Some(field) = FieldStart::parse(line) {
                if let Some(field) = current.take().map(FieldBuilder::finish) {
                    fields.push(field);
                }
                current = Some(FieldBuilder::new(field));
                index += 1;
                continue;
            }

            let Some(field) = &mut current else {
                break;
            };

            let trimmed = line.trim();
            if trimmed.is_empty() {
                let mut next_non_blank = index + 1;
                while let Some(next_line) = lines.get(next_non_blank)
                    && next_line.trim().is_empty()
                {
                    next_non_blank += 1;
                }

                if let Some(next_line) = lines.get(next_non_blank)
                    && (FieldStart::parse(next_line).is_some()
                        || FieldStart::indentation(next_line) > field.indent)
                {
                    field.lines.push(String::new());
                    field.raw_lines.push((*line).to_string());
                    index += 1;
                    continue;
                }

                break;
            }

            if FieldStart::indentation(line) > field.indent {
                field.lines.push(trimmed.to_string());
                field.raw_lines.push((*line).to_string());
                index += 1;
            } else {
                break;
            }
        }

        if let Some(field) = current.map(FieldBuilder::finish) {
            fields.push(field);
        }

        (Self { fields }, index)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Field {
    Parameter(ParameterField),
    ParameterType(ParameterTypeField),
    Returns(ReturnsField),
    ReturnType(ReturnTypeField),
    Raises(RaisesField),
    Unsupported(UnsupportedField),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParameterField {
    name: String,
    ty: Option<String>,
    description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParameterTypeField {
    name: String,
    ty: String,
    raw: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ReturnsField {
    name: Option<String>,
    description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ReturnTypeField {
    ty: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RaisesField {
    exception: Option<String>,
    description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct UnsupportedField {
    raw: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FieldStart {
    indent: usize,
    kind: FieldKind,
    body: String,
    raw: String,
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
            raw: line.to_string(),
        })
    }

    fn indentation(line: &str) -> usize {
        leading_indentation(line).len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FieldKind {
    Parameter { name: String, ty: Option<String> },
    ParameterType { name: String },
    Returns { name: Option<String> },
    ReturnType,
    Raises { exception: Option<String> },
    Unsupported,
}

impl FieldKind {
    fn parse(name: &str, argument: &str) -> Self {
        match name {
            "param" | "parameter" | "arg" | "argument" | "key" | "keyword" => {
                Self::parse_parameter_argument(argument)
                    .map(|(ty, name)| Self::Parameter { name, ty })
                    .unwrap_or(Self::Unsupported)
            }
            "type" => {
                let name = argument.trim();
                if name.is_empty() {
                    Self::Unsupported
                } else {
                    Self::ParameterType {
                        name: Self::normalize_parameter_name(name),
                    }
                }
            }
            "return" | "returns" => {
                let name = argument.trim();
                Self::Returns {
                    name: (!name.is_empty()).then(|| Self::normalize_parameter_name(name)),
                }
            }
            "rtype" => Self::ReturnType,
            "raises" | "raise" | "except" | "exception" => {
                let exception = argument.trim();
                Self::Raises {
                    exception: (!exception.is_empty()).then(|| exception.to_string()),
                }
            }
            _ => Self::Unsupported,
        }
    }

    fn parse_parameter_argument(argument: &str) -> Option<(Option<String>, String)> {
        let argument = argument.trim();
        if argument.is_empty() {
            return None;
        }

        let name_start = argument
            .char_indices()
            .rev()
            .find_map(|(index, char)| char.is_whitespace().then_some(index + char.len_utf8()));

        if let Some(name_start) = name_start {
            let ty = argument[..name_start].trim();
            let name = argument[name_start..].trim();
            if name.is_empty() {
                return None;
            }

            Some((
                (!ty.is_empty()).then(|| ty.to_string()),
                Self::normalize_parameter_name(name),
            ))
        } else {
            Some((None, Self::normalize_parameter_name(argument)))
        }
    }

    fn normalize_parameter_name(name: &str) -> String {
        name.trim().trim_start_matches('*').to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FieldBuilder {
    indent: usize,
    kind: FieldKind,
    lines: Vec<String>,
    raw_lines: Vec<String>,
}

impl FieldBuilder {
    fn new(start: FieldStart) -> Self {
        Self {
            indent: start.indent,
            kind: start.kind,
            lines: vec![start.body],
            raw_lines: vec![start.raw],
        }
    }

    fn finish(self) -> Field {
        let body = self.lines.join("\n").trim().to_string();
        let raw = self.raw_lines.join("\n");

        match self.kind {
            FieldKind::Parameter { name, ty } => Field::Parameter(ParameterField {
                name,
                ty,
                description: body,
            }),
            FieldKind::ParameterType { name } => Field::ParameterType(ParameterTypeField {
                name,
                ty: body,
                raw,
            }),
            FieldKind::Returns { name } => Field::Returns(ReturnsField {
                name,
                description: body,
            }),
            FieldKind::ReturnType => Field::ReturnType(ReturnTypeField { ty: body }),
            FieldKind::Raises { exception } => Field::Raises(RaisesField {
                exception,
                description: body,
            }),
            FieldKind::Unsupported => Field::Unsupported(UnsupportedField { raw }),
        }
    }
}
