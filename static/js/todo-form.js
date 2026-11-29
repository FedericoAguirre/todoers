// Progressive enhancement for the daily TODO form.
import { announce, clearInvalid, describeInvalid, qs } from './dom.js';

export function initTodoForm() {
  document.addEventListener('htmx:afterRequest', (event) => {
    const target = event.detail?.elt;
    if (!target || !target.matches('input[name^="todo-"], select[name^="category-"]')) {
      return;
    }
    if (event.detail.successful) {
      clearInvalid(target);
      announce('Saved');
    } else {
      describeInvalid(target, 'Could not save this change');
    }
  });

  document.addEventListener('DOMContentLoaded', () => {
    const addRow = qs('#add-row');
    if (addRow) {
      addRow.addEventListener('htmx:afterRequest', () => announce(''));
    }
  });
}

initTodoForm();
