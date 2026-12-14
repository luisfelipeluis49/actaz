package publications

import (
	"strconv"
	"strings"
	"unicode"
)

var blockTags = map[string]bool{"br": true, "p": true, "div": true, "li": true, "tr": true, "h1": true, "h2": true, "h3": true, "h4": true}

// named are the HTML entities the tribunals send.
var named = map[string]string{
	"amp": "&", "lt": "<", "gt": ">", "quot": `"`, "apos": "'", "#39": "'", "nbsp": " ", "ordm": "º", "ordf": "ª", "sect": "§",
	"ccedil": "ç", "atilde": "ã", "otilde": "õ", "aacute": "á", "eacute": "é", "iacute": "í", "oacute": "ó", "uacute": "ú",
	"acirc": "â", "ecirc": "ê", "ocirc": "ô", "agrave": "à",
}

// HTMLToText is tribunal HTML as plain text for display. The UI never renders
// source HTML.
func HTMLToText(html string) string {
	runes, out := []rune(html), strings.Builder{}
	for i := 0; i < len(runes); {
		switch runes[i] {
		case '<':
			i = skipTag(runes, i, &out)
		case '&':
			i = readEntity(runes, i, &out)
		default:
			out.WriteRune(runes[i])
			i++
		}
	}

	return collapse(out.String())
}

// skipTag drops a tag and writes a line break for block tags; it returns the
// index after the tag.
func skipTag(runes []rune, start int, out *strings.Builder) int {
	end := start + 1
	for end < len(runes) && runes[end] != '>' {
		end++
	}
	tag := strings.TrimLeft(string(runes[start+1:min(end, len(runes))]), "/")
	name := strings.ToLower(tag)
	if cut := strings.IndexFunc(tag, func(c rune) bool { return !isAlnum(c) }); cut >= 0 {
		name = strings.ToLower(tag[:cut])
	}
	if blockTags[name] {
		out.WriteByte('\n')
	}

	return min(end+1, len(runes))
}

func isAlnum(c rune) bool { return c < unicode.MaxASCII && (unicode.IsLetter(c) || unicode.IsDigit(c)) }

// readEntity decodes `&name;`; an unknown or unterminated entity is kept as typed.
func readEntity(runes []rune, start int, out *strings.Builder) int {
	end := start + 1
	for end < len(runes) && runes[end] != ';' && end-start-1 <= 8 {
		end++
	}
	entity := string(runes[start+1 : end])
	if end >= len(runes) || runes[end] != ';' {
		out.WriteString("&" + entity)

		return end
	}
	if text, ok := decodeEntity(entity); ok {
		out.WriteString(text)
	} else {
		out.WriteString("&" + entity + ";")
	}

	return end + 1
}

func decodeEntity(entity string) (string, bool) {
	if text, ok := named[entity]; ok {
		return text, true
	}
	code, ok := strings.CutPrefix(entity, "#")
	if !ok {
		return "", false
	}
	base := 10
	if hex, isHex := strings.CutPrefix(strings.ToLower(code), "x"); isHex {
		code, base = hex, 16
	}
	value, err := strconv.ParseUint(code, base, 32)
	if err != nil || !unicode.IsPrint(rune(value)) && value != '\n' {
		return "", false
	}

	return string(rune(value)), true
}

// collapse squeezes each line's blanks, keeps at most one empty line between
// paragraphs and trims the text.
func collapse(raw string) string {
	var text strings.Builder
	blank := 0
	for _, line := range strings.Split(raw, "\n") {
		line = strings.Join(strings.Fields(line), " ")
		if line == "" {
			blank++
			if blank > 1 || text.Len() == 0 {
				continue
			}
		} else {
			blank = 0
		}
		text.WriteString(line + "\n")
	}

	return strings.TrimSpace(text.String())
}
