package allblue_test

import (
	"fmt"

	"github.com/fewensa/allblue/go"
)

func ExampleALLBlueDevice_ToEndpoint() {
	device := allblue.ALLBlueDevice{Transport: allblue.TransportSerial, Serial: &allblue.SerialDetail{Path: "/dev/ttyS1"}}
	endpoint, err := device.ToEndpoint()
	fmt.Println(endpoint.EndpointKind() == allblue.TransportSerial, err)
	// Output: true <nil>
}
