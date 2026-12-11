package sealed_test

import "fmt"

func formatted(v any) string { return fmt.Sprintf("%v %+v %#v %s", v, v, v, v) }
