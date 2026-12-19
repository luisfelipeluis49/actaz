use super::StatementParseError;

pub(super) fn parse_ofx_date(value: &str) -> Option<String> {
    let value = value.trim();
    let (date_time, suffix) = if let Some(open) = value.find('[') {
        let inner = value.get(open + 1..)?.strip_suffix(']')?;
        (&value[..open], inner)
    } else {
        let offset = value
            .get(8..)?
            .find(['+', '-'])
            .map(|offset| offset + 8)
            .unwrap_or(value.len());
        (&value[..offset], &value[offset..])
    };
    if !valid_ofx_timezone(suffix) {
        return None;
    }
    let date = date_time.get(..8)?;
    if !date.bytes().all(|byte| byte.is_ascii_digit()) || !valid_ofx_time(&date_time[8..]) {
        return None;
    }
    let result = format!("{}-{}-{}", &date[..4], &date[4..6], &date[6..8]);
    valid_iso_date(&result).then_some(result)
}

/// Validates the optional `HHMMSS[.fff]` tail after the date; an empty tail is valid.
fn valid_ofx_time(rest: &str) -> bool {
    if rest.is_empty() {
        return true;
    }
    let Some(time) = rest.get(..6) else {
        return false;
    };
    if !time.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    let (Ok(hour), Ok(minute), Ok(second)) = (
        time[..2].parse::<u32>(),
        time[2..4].parse::<u32>(),
        time[4..6].parse::<u32>(),
    ) else {
        return false;
    };
    if hour > 23 || minute > 59 || second > 60 {
        return false;
    }
    if rest.len() <= 6 {
        return true;
    }
    let Some(fraction) = rest[6..].strip_prefix('.') else {
        return false;
    };
    !fraction.is_empty() && fraction.len() <= 3 && fraction.bytes().all(|byte| byte.is_ascii_digit())
}

fn valid_ofx_timezone(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    let value = value.strip_prefix(['+', '-']).unwrap_or("");
    let (hours, zone_valid) = if let Some((hours, zone)) = value.split_once(':') {
        (
            hours,
            !zone.is_empty() && zone.bytes().all(|byte| byte.is_ascii_alphanumeric()),
        )
    } else {
        (value, true)
    };
    !hours.is_empty()
        && hours.len() <= 2
        && hours.bytes().all(|b| b.is_ascii_digit())
        && hours.parse::<u32>().is_ok_and(|hour| hour <= 14)
        && zone_valid
}

pub(super) fn decode_windows_1252(bytes: &[u8]) -> String {
    const C1: [char; 32] = [
        '€', '\u{0081}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{008d}', 'Ž', '\u{008f}',
        '\u{0090}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{009d}', 'ž', 'Ÿ',
    ];
    bytes
        .iter()
        .map(|byte| match byte {
            0x80..=0x9f => C1[(byte - 0x80) as usize],
            _ => char::from(*byte),
        })
        .collect()
}

pub(super) fn decode_entities(value: &str) -> Result<String, StatementParseError> {
    let mut decoded = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find('&') {
        decoded.push_str(&rest[..start]);
        let entity_tail = &rest[start + 1..];
        let end = entity_tail.find(';').ok_or(StatementParseError)?;
        let entity = &entity_tail[..end];
        let character = match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            numeric if numeric.starts_with("#x") || numeric.starts_with("#X") => {
                char::from_u32(u32::from_str_radix(&numeric[2..], 16).map_err(|_| StatementParseError)?)
                    .filter(|ch| *ch != '\0')
                    .ok_or(StatementParseError)?
            }
            numeric if numeric.starts_with('#') => {
                char::from_u32(numeric[1..].parse::<u32>().map_err(|_| StatementParseError)?)
                    .filter(|ch| *ch != '\0')
                    .ok_or(StatementParseError)?
            }
            _ => return Err(StatementParseError),
        };
        decoded.push(character);
        rest = &entity_tail[end + 1..];
    }
    decoded.push_str(rest);
    Ok(decoded)
}

pub(super) fn count_aggregate_tags(upper: &str, name: &str) -> usize {
    let mut count = 0;
    let mut offset = 0;
    let open = format!("<{name}");
    while let Some(relative) = upper[offset..].find(&open) {
        let start = offset + relative;
        let boundary = upper.as_bytes().get(start + open.len()).copied();
        if boundary.is_some_and(|byte| byte == b'>' || byte.is_ascii_whitespace()) {
            count += 1;
        }
        offset = start + open.len();
    }
    count
}

pub(super) fn has_aggregate_close(upper: &str, name: &str) -> bool {
    upper.contains(&format!("</{name}>"))
}

pub(super) fn parse_pt_date(value: &str) -> Option<String> {
    let mut parts = value.split('/');
    let day = parts.next()?;
    let month = parts.next()?;
    let year = parts.next()?;
    if parts.next().is_some() || day.len() != 2 || month.len() != 2 || year.len() != 4 {
        return None;
    }
    let result = format!("{year}-{month}-{day}");
    valid_iso_date(&result).then_some(result)
}

fn valid_iso_date(value: &str) -> bool {
    let mut parts = value.split('-');
    let (Some(year), Some(month), Some(day), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if year.len() != 4 || month.len() != 2 || day.len() != 2 {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (year.parse::<u32>(), month.parse::<u32>(), day.parse::<u32>()) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    (1..=max_day).contains(&day)
}

pub(super) fn extract_blocks<'a>(text: &'a str, name: &str) -> Result<Vec<&'a str>, StatementParseError> {
    let upper = text.to_ascii_uppercase();
    let start_tag = format!("<{name}");
    let end_tag = format!("</{name}>");
    let mut blocks = Vec::new();
    let mut offset = 0;
    while let Some(relative_start) = upper[offset..].find(&start_tag) {
        let start = offset + relative_start;
        let boundary = upper
            .as_bytes()
            .get(start + start_tag.len())
            .copied()
            .ok_or(StatementParseError)?;
        if boundary != b'>' && !boundary.is_ascii_whitespace() {
            offset = start + start_tag.len();
            continue;
        }
        let content_start = upper[start..].find('>').ok_or(StatementParseError)? + start + 1;
        let relative_end = upper[content_start..].find(&end_tag).ok_or(StatementParseError)?;
        let end = content_start + relative_end;
        blocks.push(&text[content_start..end]);
        offset = end + end_tag.len();
    }
    Ok(blocks)
}

pub(super) fn find_block<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    extract_blocks(text, name).ok()?.into_iter().next()
}

pub(super) fn tag_value(block: &str, name: &str) -> Option<String> {
    let upper = block.to_ascii_uppercase();
    let start = upper.find(&format!("<{name}>"))? + name.len() + 2;
    let tail = &block[start..];
    let end = tail.find(['<', '\r', '\n']).unwrap_or(tail.len());
    let value = tail[..end].trim();
    (!value.is_empty()).then(|| value.to_owned())
}
