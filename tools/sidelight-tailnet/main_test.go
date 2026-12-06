package main

import (
	"strings"
	"testing"
)

func TestRedactHidesLinksAndEmails(t *testing.T) {
	got := redact("active login: someone.name@example.co.uk; visit https://login.tailscale.com/a/0123abc to sign in")
	if strings.Contains(got, "@") || strings.Contains(got, "example.co.uk") || strings.Contains(got, "login.tailscale.com") {
		t.Fatalf("redact left something private: %q", got)
	}
	if !strings.Contains(got, "active login:") {
		t.Fatalf("redact took too much: %q", got)
	}
}
