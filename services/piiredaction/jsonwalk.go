package piiredaction

import (
	"bytes"
	"encoding/json"
)

// mapStrings rewrites every string value and object key of a JSON document
// with fn, in document order (serde_json keeps insertion order here, so the
// placeholder numbering follows it). Numbers, booleans and null are kept.
// A document that does not parse is returned unchanged.
func mapStrings(raw json.RawMessage, fn func(string) string) json.RawMessage {
	if len(bytes.TrimSpace(raw)) == 0 {
		return raw
	}
	decoder := json.NewDecoder(bytes.NewReader(raw))
	decoder.UseNumber()
	var out bytes.Buffer
	if err := walk(decoder, &out, fn); err != nil {
		return raw
	}

	return json.RawMessage(out.Bytes())
}

func walk(decoder *json.Decoder, out *bytes.Buffer, fn func(string) string) error {
	token, err := decoder.Token()
	if err != nil {
		return err
	}
	if delim, ok := token.(json.Delim); ok {
		return walkContainer(decoder, out, fn, delim)
	}

	return writeScalar(out, token, fn)
}

func walkContainer(decoder *json.Decoder, out *bytes.Buffer, fn func(string) string, open json.Delim) error {
	closing := map[json.Delim]json.Delim{'{': '}', '[': ']'}[open]
	out.WriteByte(byte(open))
	if err := walkMembers(decoder, out, fn, open == '{'); err != nil {
		return err
	}
	if _, err := decoder.Token(); err != nil {
		return err
	}
	out.WriteByte(byte(closing))

	return nil
}

func walkMembers(decoder *json.Decoder, out *bytes.Buffer, fn func(string) string, keyed bool) error {
	for first := true; decoder.More(); first = false {
		if !first {
			out.WriteByte(',')
		}
		if keyed {
			if err := walkKey(decoder, out, fn); err != nil {
				return err
			}
		}
		if err := walk(decoder, out, fn); err != nil {
			return err
		}
	}

	return nil
}

func walkKey(decoder *json.Decoder, out *bytes.Buffer, fn func(string) string) error {
	token, err := decoder.Token()
	if err != nil {
		return err
	}
	key, _ := token.(string)
	writeString(out, fn(key))
	out.WriteByte(':')

	return nil
}

func writeScalar(out *bytes.Buffer, token json.Token, fn func(string) string) error {
	switch value := token.(type) {
	case string:
		writeString(out, fn(value))
	case json.Number:
		out.WriteString(value.String())
	default:
		encoded, err := json.Marshal(value)
		if err != nil {
			return err
		}
		out.Write(encoded)
	}

	return nil
}

func writeString(out *bytes.Buffer, text string) {
	encoder := json.NewEncoder(out)
	encoder.SetEscapeHTML(false)
	_ = encoder.Encode(text)
	out.Truncate(out.Len() - 1)
}
