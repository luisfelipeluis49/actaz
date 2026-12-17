package piiredaction_test

// Synthetic pt-BR fixture for the PII redaction gate (#213), ported from
// tests/common/pii_fixture.rs. Every identifier is made up: no real person, firm or case.

type positive struct{ text, value string }

var cpfFixture = []positive{
	{"O cliente José Exemplo, CPF 526.018.159-06, mora em São Paulo.", "526.018.159-06"},
	{"CPF: 083.016.613-05.", "083.016.613-05"},
	{"Documentos (186.091.390-34) anexados.", "186.091.390-34"},
	{"cpf 99603082430 informado sem máscara", "99603082430"},
	{"Autor: 628.194.821-12; réu: outro.", "628.194.821-12"},
	{"Titular 993.518.190-19\nTelefone fixo na ficha", "993.518.190-19"},
}

var cnpjFixture = []positive{
	{"Empresa Exemplo Ltda, CNPJ 93.786.579/7543-07, matriz.", "93.786.579/7543-07"},
	{"CNPJ: 23.194.875/7491-60.", "23.194.875/7491-60"},
	{"Filial (18.625.276/0189-25) em Campinas.", "18.625.276/0189-25"},
	{"cnpj sem máscara 55597971147170 no contrato", "55597971147170"},
}

var cnjFixture = []positive{
	{"Processo 1017865-10.2023.8.26.0100 em andamento.", "1017865-10.2023.8.26.0100"},
	{"Autos nº 5194350-89.2023.8.19.0001, 3ª Vara.", "5194350-89.2023.8.19.0001"},
	{"Ver (9696329-54.2023.8.13.0024).", "9696329-54.2023.8.13.0024"},
	{"Recurso no 7476612-08.2023.8.07.0003.", "7476612-08.2023.8.07.0003"},
	{"Número sem máscara 10178651020238260100 citado", "10178651020238260100"},
}

var oabFixture = []positive{
	{"Advogada Ana Exemplo, OAB/SP 123.456, assina.", "OAB/SP 123.456"},
	{"Dr. Beto, OAB 123456/SP.", "OAB 123456/SP"},
	{"OAB-RJ nº 98765 constituído.", "OAB-RJ nº 98765"},
	{"inscrição oab/mg 12345A suplementar", "oab/mg 12345A"},
	{"OAB/DF n.º 4321.", "OAB/DF n.º 4321"},
	{"OAB SP 54321 e outro", "OAB SP 54321"},
}

var emailFixture = []positive{
	{"Escreva para joao.silva@exemplo.com.br hoje.", "joao.silva@exemplo.com.br"},
	{"contato+lead@escritorio-exemplo.adv.br", "contato+lead@escritorio-exemplo.adv.br"},
	{"De: <maria_s@ex.com> Para: outro", "maria_s@ex.com"},
	{"e-mail: a.b@ex.com.", "a.b@ex.com"},
}

var phoneFixture = []positive{
	{"Fone (11) 99987-6543 para recados.", "(11) 99987-6543"},
	{"WhatsApp +55 11 99987-6543.", "+55 11 99987-6543"},
	{"Fixo 11 3234-5678 comercial", "11 3234-5678"},
	{"Cel (21)98765-4321", "(21)98765-4321"},
	{"tel 11999876543 anotado", "11999876543"},
	{"Ligar (55) 3234-5678.", "(55) 3234-5678"},
}

var negatives = [][2]string{
	{"CPF", "CPF 526.018.159-07 com dígito errado"},
	{"CPF", "sequência 111.111.111-11 repetida"},
	{"CPF", "ficha 123.456.789-00"},
	{"CPF", "protocolo 526018159061 longo demais"},
	{"CNPJ", "CNPJ 93.786.579/7543-08 com dígito errado"},
	{"CNPJ", "zeros 00.000.000/0000-00"},
	{"CNJ", "Processo 1017865-11.2023.8.26.0100 dígito errado"},
	{"CNJ", "Processo 1017865-10.2023.8.26 incompleto"},
	{"OAB", "A OAB aprovou a medida."},
	{"OAB", "OAB/XX 12345 seção inexistente"},
	{"OAB", "número 123456/SP sem a palavra OAB"},
	{"OAB", "Conselho da OAB/SP deliberou"},
	{"EMAIL", "enviar para joao@ depois"},
	{"EMAIL", "caixa @exemplo sem usuário"},
	{"EMAIL", "joao@localhost interno"},
	{"EMAIL", "o preço é 10@2 por unidade"},
	{"PHONE", "Nº 11 0000-0000 inválido"},
	{"PHONE", "DDD 10 99987-6543 inexistente"},
	{"PHONE", "Data 2026-12-10 e prazo de 15 dias"},
	{"PHONE", "Valor R$ 1.234,56 e Lei 8.906/1994, art. 219 do CPC"},
	{"PHONE", "Vara 3 e 1/2/2026"},
}
