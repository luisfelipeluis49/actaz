import { Container, cx, type } from '../../components/site/ui';
import { InnerHero } from '../../components/site/sections';
import { firm, heroText } from '../../components/site/content';
import SiteLayout from '../../layouts/SiteLayout';

export default function Privacy() {
    return (
        <SiteLayout
            title="Política de Privacidade"
            description="Como os dados enviados pelo site da Gammaro & Gonçalves são tratados."
        >
            <InnerHero title="Política de Privacidade" text={heroText.privacidade} />
            <article className="py-16 lg:py-24">
                <Container className="max-w-4xl">
                    <p className="mb-10 text-sm text-ink">Informações sobre o funcionamento atual deste site.</p>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Quem recebe os dados</h2>
                        <p>A {firm.legalName} recebe os dados enviados pelos formulários deste site.</p>
                    </section>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Assistente do site</h2>
                        <p>
                            Se você usar o assistente e concluir a triagem com consentimento explícito, ele envia nome,
                            e-mail, assunto e descrição para que o escritório responda à solicitação. Esses dados são
                            registrados como contato do tipo lead. Os dados da triagem não são enviados ao provedor do
                            modelo de linguagem.
                        </p>
                        <p className="mt-4">
                            Para responder às perguntas, o servidor do escritório envia a pergunta e as últimas
                            mensagens da conversa ao Gemini, modelo de linguagem do Google, junto com as informações
                            públicas deste site. O Google trata esse conteúdo conforme os termos da API do Gemini e pode
                            usá-lo para melhorar seus produtos. O escritório registra cada pergunta, a resposta e o
                            modelo usado, para controle de qualidade e auditoria. Não escreva dados pessoais ou detalhes
                            do seu caso no assistente; para isso, use o botão “Prefiro falar com a equipe”.
                        </p>
                    </section>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Dados enviados pelos formulários</h2>
                        <p>
                            No formulário de contato, solicitamos nome, sobrenome, telefone e e-mail; a mensagem é
                            opcional. No agendamento, solicitamos nome, e-mail, telefone, área de atuação, data e
                            horário; a mensagem é opcional. Os campos são usados para receber e responder a solicitação
                            e ficam registrados como contato no sistema do escritório.
                        </p>
                        <p className="mt-4">
                            O envio depende do seu consentimento, solicitado no próprio formulário. Não inclua
                            informações sigilosas ou documentos de processo antes de conversar com a equipe.
                        </p>
                    </section>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Mapa e conteúdo externo</h2>
                        <p>
                            A página de contato exibe um mapa incorporado do Google. Ao abrir essa página, o navegador
                            carrega o mapa diretamente do Google, que recebe informações técnicas da conexão, como o
                            endereço IP, e pode usar cookies próprios. O Google trata esses dados conforme os termos e a
                            política de privacidade do serviço. O mesmo vale para o link que abre rotas no Google Maps.
                        </p>
                    </section>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Sessão e segurança</h2>
                        <p>
                            O site usa um cookie técnico de sessão para manter dados temporários entre páginas e
                            respostas dos formulários. O identificador fica no navegador; os dados da sessão, como
                            mensagens de validação e confirmação, ficam no servidor. A sessão também dá suporte à
                            proteção contra envio forjado de formulários. Esse cookie não é usado para publicidade.
                        </p>
                    </section>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Fontes do site</h2>
                        <p>
                            O navegador solicita as fontes usadas no site ao serviço Bunny Fonts. Para entregar os
                            arquivos, o serviço recebe informações técnicas da conexão, como o endereço IP.
                        </p>
                    </section>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Preferências salvas no navegador</h2>
                        <p>
                            Este site usa o armazenamento local do navegador apenas para lembrar que você fechou o aviso
                            de cookies. O assistente mantém a conversa e a triagem em andamento apenas na memória da
                            página; seus dados não são salvos nesse armazenamento.
                        </p>
                    </section>
                    <section>
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Dúvidas</h2>
                        <p>
                            Para dúvidas ou solicitações sobre os dados enviados pelo site, escreva para{' '}
                            <a className="underline [overflow-wrap:anywhere]" href={`mailto:${firm.email}`}>
                                {firm.email}
                            </a>
                            .
                        </p>
                    </section>
                </Container>
            </article>
        </SiteLayout>
    );
}
