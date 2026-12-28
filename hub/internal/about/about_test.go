package about

import (
	"strings"
	"testing"
)

func TestBannerReportsVersionAndStage(t *testing.T) {
	banner := Banner()
	if !strings.Contains(banner, Version) || !strings.Contains(banner, Stage) {
		t.Fatalf("banner missing version or stage: %s", banner)
	}
}
