// Package practiceareas lists the practice areas of the public website, whose
// slugs are also stored in legal_cases.practice_area.
package practiceareas

// Area is a practice area: its URL slug and pt-BR title.
type Area struct{ Slug, Title string }

// All lists the areas in the order of the site.
var All = []Area{
	{"direito-empresarial", "Direito Empresarial"},
	{"direito-do-trabalho", "Direito do Trabalho"},
	{"direito-tributario", "Direito Tributário"},
	{"direito-societario", "Direito Societário"},
	{"recuperacao-judicial-e-falencia", "Recuperação Judicial e Falência"},
	{"direito-do-consumidor", "Direito do Consumidor"},
	{"direito-imobiliario", "Direito Imobiliário"},
	{"direito-administrativo", "Direito Administrativo"},
}

// Find returns the area with slug.
func Find(slug string) (Area, bool) {
	for _, area := range All {
		if area.Slug == slug {
			return area, true
		}
	}

	return Area{}, false
}
