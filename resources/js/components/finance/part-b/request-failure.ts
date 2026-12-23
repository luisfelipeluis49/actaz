/**
 * Visit options for an answer that is not a validation refusal (a server error or no network): the
 * message is shown where the person is, instead of Inertia's own error overlay under the dialog.
 */
export function onRequestFailure(report: () => void) {
    const broken = () => {
        report();
        return false;
    };
    return { onHttpException: broken, onNetworkError: broken };
}

/** The same for a `useForm` dialog: the message lands under `nfse`, which `Refusal` shows. */
export function formFailure<T extends object>(
    form: { setError: (key: keyof T & string, message: string) => void },
    message: string,
) {
    return onRequestFailure(() => form.setError('nfse' as keyof T & string, message));
}
