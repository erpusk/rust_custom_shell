use pest::Parser;
use pest_derive::Parser;

#[derive(Parser)]
#[grammar_inline = r#"
line = { SOI ~ (list_item ~ (semicolon ~ list_item)* ~ semicolon?)? ~ EOI }
list_item = { and_or ~ background? }
and_or = { pipeline ~ ((and_op | or_op) ~ pipeline)* }
pipeline = { command ~ (pipe_op ~ command)* }
command = { command_item+ }
command_item = { redirect | word }
redirect = { (stderr_redirect | stdout_redirect) ~ word }
word = @{ (double_quoted | single_quoted | bare)+ }
double_quoted = { "\"" ~ ("\\" ~ ANY | !"\"" ~ ANY)* ~ "\"" }
single_quoted = { "'" ~ (!"'" ~ ANY)* ~ "'" }
bare = { (!(WHITESPACE | "&&" | "||" | "|" | "&" | ";" | ">" | "\"" | "'") ~ ANY)+ }
stderr_redirect = { "2>" }
stdout_redirect = { ">" }
and_op = { "&&" }
or_op = { "||" }
pipe_op = { "|" }
background = { "&" }
semicolon = { ";" }
WHITESPACE = _{ " " | "\t" | "\r" | "\n" }
"#]
pub struct ShellParser;

#[derive(Debug, PartialEq, Eq)]
pub struct Line {
    pub items: Vec<ListItem>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ListItem {
    pub expression: AndOr,
    pub background: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct AndOr {
    pub pipelines: Vec<Pipeline>,
    pub operators: Vec<LogicalOp>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum LogicalOp {
    And,
    Or,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Pipeline {
    pub commands: Vec<Command>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Command {
    pub words: Vec<Word>,
    pub redirects: Vec<Redirect>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Word {
    pub raw: String,
    pub text: String,
    pub segments: Vec<WordSegment>,
    pub expand_glob: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct WordSegment {
    pub text: String,
    pub expand_variables: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Redirect {
    pub fd: RedirectFd,
    pub target: Word,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RedirectFd {
    Stdout,
    Stderr,
}

pub fn parse_line(input: &str) -> Result<Line, String> {
    let pairs = ShellParser::parse(Rule::line, input).map_err(|error| error.to_string())?;
    let mut line = Line { items: Vec::new() };

    for pair in pairs {
        for child in pair.into_inner() {
            if child.as_rule() == Rule::list_item {
                line.items.push(parse_list_item(child)?);
            }
        }
    }

    Ok(line)
}

fn parse_list_item(pair: pest::iterators::Pair<'_, Rule>) -> Result<ListItem, String> {
    let mut expression = None;
    let mut background = false;

    for child in pair.into_inner() {
        match child.as_rule() {
            Rule::and_or => expression = Some(parse_and_or(child)?),
            Rule::background => background = true,
            _ => {}
        }
    }

    Ok(ListItem {
        expression: expression.ok_or_else(|| "syntax error: expected command".to_string())?,
        background,
    })
}

fn parse_and_or(pair: pest::iterators::Pair<'_, Rule>) -> Result<AndOr, String> {
    let mut pipelines = Vec::new();
    let mut operators = Vec::new();

    for child in pair.into_inner() {
        match child.as_rule() {
            Rule::pipeline => pipelines.push(parse_pipeline(child)?),
            Rule::and_op => operators.push(LogicalOp::And),
            Rule::or_op => operators.push(LogicalOp::Or),
            _ => {}
        }
    }

    Ok(AndOr {
        pipelines,
        operators,
    })
}

fn parse_pipeline(pair: pest::iterators::Pair<'_, Rule>) -> Result<Pipeline, String> {
    let commands = pair
        .into_inner()
        .filter(|child| child.as_rule() == Rule::command)
        .map(parse_command)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Pipeline { commands })
}

fn parse_command(pair: pest::iterators::Pair<'_, Rule>) -> Result<Command, String> {
    let mut command = Command {
        words: Vec::new(),
        redirects: Vec::new(),
    };

    for item in pair.into_inner() {
        let item = item
            .into_inner()
            .next()
            .ok_or_else(|| "syntax error: empty command item".to_string())?;
        match item.as_rule() {
            Rule::word => command.words.push(parse_word(item)),
            Rule::redirect => {
                let mut parts = item.into_inner();
                let operator = parts
                    .next()
                    .ok_or_else(|| "syntax error: missing redirect operator".to_string())?;
                let target = parts
                    .next()
                    .ok_or_else(|| "syntax error: missing redirect target".to_string())?;
                let fd = match operator.as_rule() {
                    Rule::stderr_redirect => RedirectFd::Stderr,
                    _ => RedirectFd::Stdout,
                };
                command.redirects.push(Redirect {
                    fd,
                    target: parse_word(target),
                });
            }
            _ => return Err("syntax error: unexpected command item".to_string()),
        }
    }

    Ok(command)
}

fn parse_word(pair: pest::iterators::Pair<'_, Rule>) -> Word {
    let raw = pair.as_str().to_string();
    let mut segments = Vec::new();
    let mut segment_text = String::new();
    let mut segment_expands = true;
    let mut quote = None;
    let mut escaped = false;
    let mut expand_glob = false;

    for ch in raw.chars() {
        if escaped {
            if ch != '\n' {
                if !matches!(ch, '"' | '\\' | '$' | '`') {
                    segment_text.push('\\');
                }
                segment_text.push(ch);
            }
            escaped = false;
        } else if quote == Some('"') && ch == '\\' {
            escaped = true;
        } else if quote.is_none() && (ch == '\'' || ch == '"') {
            quote = Some(ch);
        } else if quote == Some(ch) {
            quote = None;
        } else {
            if quote.is_none() && matches!(ch, '*' | '$') {
                expand_glob = true;
            }
            let expands = quote != Some('\'');
            if !segment_text.is_empty() && segment_expands != expands {
                segments.push(WordSegment {
                    text: std::mem::take(&mut segment_text),
                    expand_variables: segment_expands,
                });
            }
            if segment_text.is_empty() {
                segment_expands = expands;
            }
            segment_text.push(ch);
        }
    }

    if !segment_text.is_empty() {
        segments.push(WordSegment {
            text: segment_text,
            expand_variables: segment_expands,
        });
    }
    let text = segments
        .iter()
        .map(|segment| segment.text.as_str())
        .collect();

    Word {
        raw,
        text,
        segments,
        expand_glob,
    }
}
