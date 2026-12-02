package allblue

import "testing"

func TestChannelAlias(t *testing.T) {
	channel, _ := loop(t)
	var alias *ALLBlueChannel = channel
	if alias != channel {
		t.Fatal("channel alias changed the handle")
	}
}
