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

  // Clone errors arrive as a non-2xx response, so HTMX does not swap them in.
  // Surface the server's message next to the target date instead.
  document.addEventListener('htmx:beforeRequest', (event) => {
    if (!event.detail?.elt?.matches('#clone-form')) {
      return;
    }
    const target = qs('#clone-target');
    const status = qs('#clone-status');
    if (target) {
      clearInvalid(target);
    }
    if (status) {
      status.textContent = '';
    }
  });

  document.addEventListener('htmx:responseError', (event) => {
    if (!event.detail?.elt?.matches('#clone-form')) {
      return;
    }
    const target = qs('#clone-target');
    const status = qs('#clone-status');
    const message =
      event.detail.xhr?.responseText?.trim() || 'Could not clone this day.';
    if (target) {
      describeInvalid(target, message);
    }
    if (status) {
      status.textContent = message;
    }
  });
}

initTodoForm();
