package agents

import "strings"

var (
	imageMimes = set("image/png", "image/jpeg", "image/webp", "image/heic", "image/heif")
	audioMimes = set("audio/wav", "audio/mp3", "audio/aiff", "audio/aac", "audio/ogg", "audio/flac", "audio/mpeg",
		"audio/m4a", "audio/l16", "audio/opus", "audio/alaw", "audio/mulaw", "audio/webm")
	videoMimes = set("video/mp4", "video/mpeg", "video/mov", "video/avi", "video/x-flv", "video/mpg",
		"video/webm", "video/wmv", "video/3gpp")
)

func set(items ...string) map[string]bool {
	out := map[string]bool{}
	for _, item := range items {
		out[item] = true
	}

	return out
}

// contentKind is the Interactions content type of a MIME type, or "" when unsupported.
func contentKind(mime string) string {
	mime = strings.ToLower(strings.TrimSpace(mime))
	switch {
	case mime == "application/pdf":
		return "document"
	case imageMimes[mime]:
		return "image"
	case audioMimes[mime]:
		return "audio"
	case videoMimes[mime]:
		return "video"
	}

	return ""
}

// IsSupportedMime reports whether the provider accepts the MIME type as a part.
func IsSupportedMime(mime string) bool { return contentKind(mime) != "" }

// messageContent converts a message to Interactions content parts and enforces the inline budget.
func messageContent(turn Turn) ([]map[string]any, error) {
	if len(turn.Parts) == 0 {
		return []map[string]any{{"type": "text", "text": turn.Content}}, nil
	}
	inline := 0
	out := make([]map[string]any, 0, len(turn.Parts))
	for _, part := range turn.Parts {
		converted, size, err := convertPart(part)
		if err != nil {
			return nil, err
		}
		if inline += size; inline > MaxInlineDataBytes {
			return nil, New(ErrRequestInvalid)
		}
		out = append(out, converted)
	}

	return out, nil
}

// convertPart returns the wire part and the inline bytes it carries.
func convertPart(part Part) (map[string]any, int, error) {
	mime := strings.ToLower(strings.TrimSpace(part.MimeType))
	switch part.Type {
	case PartText:
		return map[string]any{"type": "text", "text": part.Text}, 0, nil
	case PartFile:
		return convertFile(part, mime)
	case PartImage, PartDocument, PartAudio, PartVideo:
		if contentKind(mime) != part.Type {
			return nil, 0, New(ErrUnsupportedContent)
		}

		return map[string]any{"type": part.Type, "mime_type": mime, "data": part.Data}, len(part.Data), nil
	}

	return nil, 0, New(ErrUnsupportedContent)
}

func convertFile(part Part, mime string) (map[string]any, int, error) {
	kind := contentKind(mime)
	if kind == "" {
		return nil, 0, New(ErrUnsupportedContent)
	}

	return map[string]any{"type": kind, "uri": part.URI, "mime_type": mime}, 0, nil
}
