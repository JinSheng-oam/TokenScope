// Package about reports TokenScope Hub version metadata.
package about

const Version = "0.8.0"
const Stage = "M1"

func Banner() string {
	return "TokenScope Hub " + Version + " (" + Stage + ")"
}
