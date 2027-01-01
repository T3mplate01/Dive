// What PowerShell sends to others or throws away for good.
use super::{Focus, Kind, keys, label, list};

pub const MAIL: [&str; 5] = ["send-mailmessage", "outlook.application", "smtpclient", "net.mail", "microsoft.graph.mail"];

pub fn types_keys(low: &str) -> bool {
    low.contains("sendkeys") || low.contains("sendwait")
}

pub fn scratch(t: &str) -> bool {
    let t = t.trim_matches(['"', '\'', '(', ')']);
    let temp = std::env::temp_dir().display().to_string().to_lowercase();
    ["$env:temp\\", "$env:tmp\\", "%temp%\\", "${env:temp}\\", temp.as_str()].iter().any(|p| t.starts_with(p)) && !t.contains("..")
}

pub fn shell(low: &str, f: &Focus) -> Option<(Kind, String)> {
    let send = |what: &str| Some((Kind::Send, what.to_string()));
    let gone = |what: &str| Some((Kind::Delete, format!("{what}, which does not use the Recycle Bin")));
    if types_keys(low) {
        if ["^{enter}", "^~", "^({enter})"].iter().any(|k| low.contains(k)) {
            return send("the keys that send");
        }
        if (low.contains("{enter}") || low.contains('~'))
            && let Some(k) = keys("return", f)
        {
            return Some(k);
        }
    }
    if ["invokepattern", "automationelement", "uiautomation"].iter().any(|w| low.contains(w))
        && let Some((k, l)) = low.split(['"', '\'']).skip(1).step_by(2).find_map(|l| Some((label(l)?, l)))
    {
        return Some((k, format!("the button \"{l}\"")));
    }
    if ["send-mailmessage", "smtpclient", "uploadstring", "uploadfile", "uploaddata", "uploadvalues", "postasync", "putasync", "sendasync", "send-mgusermail", "submit-pnp"].iter().any(|w| low.contains(w)) || low.replace(' ', "").contains(".send()") {
        return send("a script that sends");
    }
    if low.contains("clear-recyclebin") || low.contains("invokeverb('empty") {
        return Some((Kind::Delete, "emptying the Recycle Bin".into()));
    }
    if (low.contains("]::delete(") || low.contains(".delete(")) && !low.contains("sendtorecyclebin") {
        return gone("a script that deletes");
    }
    for part in low.split([';', '|', '&', '\n', '(', ')', '{', '}']) {
        const PASSES: [&str; 14] = ["cmd", "cmd.exe", "/c", "/s", "/q", "powershell", "powershell.exe", "pwsh", "-command", "-c", "-noprofile", "start-process", "return", "."];
        let toks: Vec<&str> = part.split_whitespace().map(|t| t.trim_matches(['"', '\''])).skip_while(|t| PASSES.contains(t) || t.ends_with('=') || t.starts_with('$') && !t.contains('(')).collect();
        let Some(first) = toks.first().map(|t| t.rsplit('\\').next().unwrap_or(t).trim_end_matches(".exe")) else { continue };
        let rest = &toks[1..];
        let here = rest.iter().any(|t| ["localhost", "127.0.0.1", "[::1]"].iter().any(|h| t.contains(h)));
        let sends = match first {
            "invoke-webrequest" | "iwr" | "invoke-restmethod" | "irm" | "curl" | "wget" => {
                // Any of these may be written shorter, as far as it stays clear.
                let how = rest.windows(2).find(|w| w[0].len() > 2 && "-method".starts_with(w[0]) || w[0] == "-custommethod").map(|w| w[1]).or_else(|| rest.iter().find_map(|t| t.strip_prefix("-method:")));
                !here && (how.is_some_and(|m| !["get", "head", "options"].contains(&m)) || rest.iter().any(|t| ["-body", "-infile", "-form"].iter().any(|w| t.starts_with(w))))
            }
            "start-bitstransfer" => rest.iter().any(|t| t.contains("upload")),
            "send-mgusermail" | "msg" => true,
            _ => false,
        };
        if sends {
            return send(&format!("the {first} command"));
        }
        let what: Vec<&&str> = rest.iter().filter(|t| !t.starts_with('-') && !["/s", "/q", "/f", "/a"].contains(*t)).collect();
        // Without a name it takes what the command before it found.
        if ["remove-item", "ri", "rm", "del", "erase", "rd", "rmdir", "unlink", "sdelete", "sdelete64"].contains(&first) && (what.is_empty() || what.iter().any(|t| !scratch(t))) {
            return gone(&format!("the {first} command"));
        }
        if first == "robocopy" && rest.iter().any(|t| ["/mir", "/purge", "/mov", "/move"].contains(t)) {
            return gone("robocopy that also deletes");
        }
    }
    None
}

// Whether a script has to do with mail.
pub fn mails(low: &str) -> bool {
    MAIL.iter().any(|w| low.contains(w)) || list(low).iter().any(|w| w == "olk" || w == "outlook")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_powershell_sends_and_deletes() {
        let f = Focus::default();
        let is = |t: &str| shell(&t.to_lowercase(), &f).map(|k| k.0);
        for t in [
            "Send-MailMessage -To a@b.nl -Subject x", "$o = New-Object -ComObject Outlook.Application; $m = $o.CreateItem(0); $m.To = 'a@b.nl'; $m.Send()", "Invoke-RestMethod -Method Post -Uri https://a.nl -Body $b", "iwr https://a.nl -Method:Put", "irm https://a.nl -Body @{a=1}",
            "(New-Object Net.WebClient).UploadString('https://a.nl', 'x')", "[System.Windows.Forms.SendKeys]::SendWait('^{ENTER}')", "msg * hello",
        ] {
            assert_eq!(is(t), Some(Kind::Send), "{t}");
        }
        for t in [
            "Remove-Item 'C:\\Users\\a\\Desktop\\x.txt'", "Get-ChildItem ~\\Downloads *.tmp | Remove-Item", "gci . | % { del $_.FullName }", "cmd /c rd /s /q C:\\x", "[IO.File]::Delete('C:\\x.txt')", "Clear-RecycleBin -Force", "$x = 1; rm $x", "Remove-Item $env:TEMP\\..\\x",
        ] {
            assert_eq!(is(t), Some(Kind::Delete), "{t}");
        }
        for t in [
            "Get-ChildItem C:\\Users", "Invoke-WebRequest https://a.nl -OutFile x.html", "irm http://localhost:3000 -Method Post -Body x", "Remove-Item $env:TEMP\\dive\\x -Recurse", "Get-Process | Sort-Object CPU", "New-Item -ItemType Directory C:\\x", "Start-Process notepad", "git status",
            "[Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile('x','OnlyErrorDialogs','SendToRecycleBin')", "Copy-Item a b",
        ] {
            assert_eq!(is(t), None, "{t}");
        }
    }
}
