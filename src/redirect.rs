// The file names after > and 2>. None means "not redirected".
pub struct Redirects {
    pub stdout_file: Option<String>,
    pub stderr_file: Option<String>,
}

// Takes the words of a line, e.g. ["echo", "hi", ">", "out.txt"].
// Returns the command words without the redirects (["echo", "hi"]) and the file names (stdout_file = "out.txt").
pub fn parse(words: &[&str]) -> Result<(Vec<String>, Redirects), String> {
    let mut command_words: Vec<String> = Vec::new();
    let mut redirects = Redirects {
        stdout_file: None,
        stderr_file: None,
    };

    let mut i = 0;
    while i < words.len() {
        let word = words[i];

        if word == ">" || word == "2>" {
            // The file name is the word right after the operator
            if i + 1 >= words.len() {
                return Err(format!("syntax error: no file name after {}", word));
            }
            let file_name = words[i + 1].to_string();

            if word == ">" {
                redirects.stdout_file = Some(file_name);
            } else {
                redirects.stderr_file = Some(file_name);
            }

            i += 2; // skip both the operator and the file name
        } else {
            command_words.push(word.to_string());
            i += 1;
        }
    }

    Ok((command_words, redirects))
}