package sitetheme

import (
	"bytes"
	"errors"
	"image"
	// Registers the JPEG decoder with image.Decode.
	_ "image/jpeg"
	"image/png"

	// Registers the WebP decoder with image.Decode.
	_ "golang.org/x/image/webp"
)

// Messages (pt-BR) of the image errors.
const (
	MsgImageEmpty      = "Selecione uma imagem válida."
	MsgImageTooLarge   = "A imagem excede o tamanho máximo permitido."
	MsgImageFormat     = "Formato não suportado. Envie PNG, JPEG ou WebP (SVG não é permitido)."
	MsgImageCorrupt    = "Não foi possível processar a imagem enviada."
	MsgImageDimensions = "As dimensões da imagem estão fora do limite permitido (mínimo 16×16 px)."
)

const minImageDim = 16

// Kind is a theme asset: the logo or the favicon.
type Kind struct {
	Field    string
	MaxBytes int
	MaxDim   int
}

// The two theme assets and their limits.
var (
	Logo    = Kind{"logo", 2 * 1024 * 1024, 2048}
	Favicon = Kind{"favicon", 512 * 1024, 512}
)

// Sanitized is the clean PNG that replaces an upload.
type Sanitized struct {
	Bytes  []byte
	Mime   string
	Width  int
	Height int
}

// Sniff returns the raster format from the magic bytes: "png", "jpeg" or
// "webp". SVG and anything else is "".
func Sniff(data []byte) string {
	trimmed := bytes.TrimLeft(data, " \t\r\n\f")
	switch {
	case bytes.HasPrefix(trimmed, []byte("<")):
		return ""
	case bytes.HasPrefix(data, []byte("\x89PNG\r\n\x1a\n")):
		return "png"
	case bytes.HasPrefix(data, []byte{0xff, 0xd8, 0xff}):
		return "jpeg"
	case len(data) >= 12 && string(data[:4]) == "RIFF" && string(data[8:12]) == "WEBP":
		return "webp"
	}

	return ""
}

// Sanitize validates an upload, checks its declared dimensions before decoding
// a single pixel (a decompression bomb declares a huge size in a tiny file),
// and re-encodes it as PNG, which drops every EXIF, GPS, XMP and text chunk.
func Sanitize(data []byte, kind Kind) (Sanitized, *FieldError) {
	fail := func(message string) (Sanitized, *FieldError) { return Sanitized{}, &FieldError{kind.Field, message} }

	if len(data) == 0 {
		return fail(MsgImageEmpty)
	}

	if len(data) > kind.MaxBytes {
		return fail(MsgImageTooLarge)
	}

	if Sniff(data) == "" {
		return fail(MsgImageFormat)
	}

	config, _, err := image.DecodeConfig(bytes.NewReader(data))
	if err != nil {
		return fail(MsgImageCorrupt)
	}

	if config.Width < minImageDim || config.Height < minImageDim || config.Width > kind.MaxDim || config.Height > kind.MaxDim {
		return fail(MsgImageDimensions)
	}

	out, err := reencode(data)
	if err != nil {
		return fail(MsgImageCorrupt)
	}

	return Sanitized{out, "image/png", config.Width, config.Height}, nil
}

func reencode(data []byte) ([]byte, error) {
	decoded, _, err := image.Decode(bytes.NewReader(data))
	if err != nil {
		return nil, err
	}

	var out bytes.Buffer
	if err := png.Encode(&out, decoded); err != nil {
		return nil, errors.Join(errors.New("encode png"), err)
	}

	return out.Bytes(), nil
}
