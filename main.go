// Command actaz is the ActaZ web application and console entrypoint.
package main

import (
	laravel "go.laravel.com"

	"github.com/luisfelipeluis49/actaz/bootstrap"
)

func main() {
	laravel.Run(bootstrap.Options())
}
