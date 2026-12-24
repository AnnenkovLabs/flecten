/** Which part of a long list one page of the menu shows. `more`: the source has further items. */
export function paginate(count: number, per: number, at: number, more = false) {
  const pages = Math.max(1, Math.ceil(count / per));
  const page = Math.min(Math.max(0, at), more ? pages : pages - 1);
  return {
    page,
    start: page * per,
    end: page * per + per,
    previous: page > 0,
    next: page < pages - 1 || more,
    /** This page reaches past what is loaded. */
    fetch: more && (page + 1) * per > count,
    label: `${page + 1} / ${pages}${more ? "+" : ""}`,
    single: pages === 1 && !more,
  };
}
