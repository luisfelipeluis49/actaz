package brdocuments_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/support/brdocuments"
)

func TestValidatesCPFCheckDigits(t *testing.T) {
	t.Parallel()
	if got, ok := brdocuments.ParseCPF("529.982.247-25"); !ok || got != "52998224725" {
		t.Fatalf("got %q %v", got, ok)
	}
	if got, ok := brdocuments.ParseCPF("52998224725"); !ok || got != "52998224725" {
		t.Fatalf("got %q %v", got, ok)
	}
	for _, bad := range []string{"529.982.247-24", "111.111.111-11", "5299822472", "529a98224725"} {
		if _, ok := brdocuments.ParseCPF(bad); ok {
			t.Errorf("expected invalid CPF for %q", bad)
		}
	}
}

func TestValidatesCNPJCheckDigits(t *testing.T) {
	t.Parallel()
	if got, ok := brdocuments.ParseCNPJ("11.222.333/0001-81"); !ok || got != "11222333000181" {
		t.Fatalf("got %q %v", got, ok)
	}
	if got, ok := brdocuments.ParseCNPJ("11222333000181"); !ok || got != "11222333000181" {
		t.Fatalf("got %q %v", got, ok)
	}
	for _, bad := range []string{"11.222.333/0001-80", "00.000.000/0000-00"} {
		if _, ok := brdocuments.ParseCNPJ(bad); ok {
			t.Errorf("expected invalid CNPJ for %q", bad)
		}
	}
	if got := brdocuments.FormatCNPJ("11222333000181"); got != "11.222.333/0001-81" {
		t.Fatalf("FormatCNPJ = %q", got)
	}
	if got := brdocuments.MaskCPF("25"); got != "***.***.***-25" {
		t.Fatalf("MaskCPF = %q", got)
	}
}
