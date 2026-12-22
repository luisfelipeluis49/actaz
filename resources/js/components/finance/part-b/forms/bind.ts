/** A form that keeps texts under these names; any `useForm` with them is one. */
type TextForm<K extends string> = {
    data: Record<K, string>;
    setData: (field: K, value: string) => void;
};

/** What a text field or a select needs to show and change one text of the form. */
export function bind<K extends string>(form: TextForm<K>, field: K) {
    return {
        value: form.data[field],
        onChange: (event: { target: { value: string } }) => form.setData(field, event.target.value),
    };
}

/** The same for a month, which the server keeps as its first day. */
export function bindMonth<K extends string>(form: TextForm<K>, field: K) {
    return {
        value: form.data[field].slice(0, 7),
        onChange: ({ target }: { target: { value: string } }) =>
            form.setData(field, target.value && `${target.value}-01`),
    };
}
