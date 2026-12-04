package allblue_test

import (
	"context"
	"fmt"
	"os"
	"testing"
	"time"

	"github.com/fewensa/allblue/go"
	"github.com/fewensa/allblue/go/classic"
)

func TestClassicPairingFixture(t *testing.T) {
	if os.Getenv("ALLBLUE_PAIRING_FIXTURE") != "1" {
		t.Skip("Requires the scoped Classic pairing ABI fixture")
	}
	ctx := context.Background()
	for _, tc := range []struct {
		name, target string
		kind         allblue.PairingPromptKind
		reply        allblue.PairingReply
		want         allblue.AccessState
	}{
		{"confirm", "00:11:22:33:44:55", allblue.PairingConfirm, allblue.AcceptPairing(), allblue.AccessReady},
		{"pin", "00:11:22:33:44:66", allblue.PairingRequestPIN, allblue.SupplyPairingPIN("1234"), allblue.AccessReady},
		{"display", "00:11:22:33:44:67", allblue.PairingDisplayPIN, allblue.AcceptPairing(), allblue.AccessReady},
		{"ready", "00:11:22:33:44:68", 0, allblue.RejectPairing(), allblue.AccessReady},
		{"unsupported", "00:11:22:33:44:69", 0, allblue.RejectPairing(), allblue.AccessUnsupported},
		{"decline", "00:11:22:33:44:55", allblue.PairingConfirm, allblue.RejectPairing(), allblue.AccessDenied},
		{"cancel", "00:11:22:33:44:55", allblue.PairingConfirm, allblue.CancelPairing(), allblue.AccessCancelled},
	} {
		t.Run(tc.name, func(t *testing.T) {
			request := allblue.PairAccessRequest(classic.Endpoint{DeviceID: tc.target}).WithPairing(allblue.PairingOptions{
				Handler: func(_ context.Context, prompt allblue.PairingPrompt) (allblue.PairingReply, error) {
					if prompt.DeviceID != tc.target || prompt.Kind != tc.kind ||
						(tc.kind == allblue.PairingConfirm && (prompt.Passkey == nil || *prompt.Passkey != 321456)) ||
						(tc.kind == allblue.PairingRequestPIN && prompt.Passkey != nil) ||
						(tc.kind == allblue.PairingDisplayPIN && prompt.DisplayPIN != "0042") {
						return allblue.RejectPairing(), fmt.Errorf("unexpected prompt: %+v", prompt)
					}
					return tc.reply, nil
				},
			})
			passive, err := allblue.AccessStatus(ctx, request)
			if err != nil || passive.Status != allblue.AccessPairingNeeded {
				t.Fatalf("passive = %+v, %v", passive, err)
			}
			result, err := allblue.RequestAccess(ctx, request)
			if err != nil || result.Status != tc.want {
				t.Fatalf("pairing = %+v, %v", result, err)
			}
			defer result.Close()
			if tc.want == allblue.AccessReady {
				target, ok := result.Endpoint.(classic.Endpoint)
				if !ok || target.DeviceID != tc.target {
					t.Fatalf("lost exact paired target: %+v", result.Endpoint)
				}
				if tc.name == "confirm" && os.Getenv("ALLBLUE_PAIRING_PEER_CASES") == "1" {
					channel, err := allblue.OpenWithOptions(ctx, target, allblue.OpenOptions{})
					if err != nil {
						t.Fatal(err)
					}
					defer channel.Close()
					if err := channel.SetDeadline(time.Now().Add(time.Second)); err != nil {
						t.Fatal(err)
					}
					if _, err := channel.Write([]byte("C")); err != nil {
						t.Fatal(err)
					}
					var echo [1]byte
					if err := channel.ReadExact(echo[:]); err != nil || echo[0] != 'C' {
						t.Fatalf("paired device echo: %q, %v", echo, err)
					}
				}
			} else if result.Endpoint != nil {
				t.Fatalf("unsuccessful request produced an endpoint: %+v", result)
			}
		})
	}
}

func TestClassicPairingLateReply(t *testing.T) {
	if os.Getenv("ALLBLUE_PAIRING_FIXTURE") != "1" {
		t.Skip("Requires the scoped Classic pairing ABI fixture")
	}
	for _, cancelDuringPrompt := range []bool{false, true} {
		ctx, cancel := context.WithCancel(context.Background())
		release := make(chan struct{})
		prompted := make(chan struct{})
		request := allblue.PairAccessRequest(classic.Endpoint{DeviceID: "00:11:22:33:44:55"}).WithPairing(allblue.PairingOptions{
			Timeout: 250 * time.Millisecond,
			Handler: func(_ context.Context, _ allblue.PairingPrompt) (allblue.PairingReply, error) {
				close(prompted)
				if cancelDuringPrompt {
					cancel()
				}
				<-release
				return allblue.AcceptPairing(), nil
			},
		})
		result, err := allblue.RequestAccess(ctx, request)
		close(release)
		cancel()
		want := allblue.AccessTimeout
		if cancelDuringPrompt {
			want = allblue.AccessCancelled
		}
		select {
		case <-prompted:
		default:
			t.Fatal("fixture never sent the pending prompt")
		}
		if err != nil || result.Status != want || result.Endpoint != nil {
			t.Fatalf("cancel=%v: got %+v, %v", cancelDuringPrompt, result, err)
		}
	}
}
