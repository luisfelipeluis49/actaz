package signingapi

import "testing"

func TestOnlyHttpsZapSignAndS3HostsAreFetched(t *testing.T) {
	allowed := []string{
		"https://zapsign.s3.amazonaws.com/signed/doc.pdf?X-Amz-Signature=abc",
		"https://s3.sa-east-1.amazonaws.com/bucket/doc.pdf",
		"https://bucket.s3.sa-east-1.amazonaws.com/doc.pdf",
		"https://app.zapsign.com.br/files/doc.pdf",
	}
	for _, raw := range allowed {
		if !SignedFileURLAllowed(raw) {
			t.Fatalf("expected allowed URL, got false: %s", raw)
		}
	}
	assertRejectedSignedURLs(t)
}

func assertRejectedSignedURLs(t *testing.T) {
	t.Helper()
	rejected := []string{
		"http://zapsign.s3.amazonaws.com/doc.pdf", "https://evil.example.com/doc.pdf",
		"https://zapsign.com.br.evil.com/doc.pdf", "https://evilzapsign.com.br/doc.pdf",
		"https://ec2.amazonaws.com/doc.pdf", "https://169.254.169.254/latest/meta-data",
		"https://user:pass@app.zapsign.com.br/doc.pdf", "https://app.zapsign.com.br:8443/doc.pdf",
		"file:///etc/passwd", "not a url",
	}
	for _, raw := range rejected {
		if SignedFileURLAllowed(raw) {
			t.Fatalf("expected rejected URL, got true: %s", raw)
		}
	}
}

func TestDownloadStopsAtTheCap(t *testing.T) {
	capBuf := NewByteCap(10)
	if err := capBuf.Declare(11); err == nil {
		t.Fatal("expected error for length 11 > 10")
	}
	if err := capBuf.Declare(10); err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if err := capBuf.Push(make([]byte, 6)); err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if err := capBuf.Push(make([]byte, 5)); err == nil {
		t.Fatal("expected error pushing 5 more bytes past cap")
	}
	if err := capBuf.Push(make([]byte, 4)); err != nil || len(capBuf.Bytes()) != 10 {
		t.Fatalf("expected 10 bytes, got %d, err=%v", len(capBuf.Bytes()), err)
	}
}
