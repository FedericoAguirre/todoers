// Progressive enhancement for the standalone Categories form.
import { announce, clearInvalid, describeInvalid, qs } from './dom.js';

export function initCategoryForm() {
  document.addEventListener('htmx:validation:validate', (event) => {
    const input = event.target;
    if (input?.id !== 'category-name') return;
    if (input.value.trim().length === 0) {
      event.preventDefault();
      describeInvalid(input, 'Enter a category name');
    }
  });

  document.addEventListener('htmx:afterRequest', (event) => {
    if (event.detail?.elt?.id !== 'category-form') return;
    const input = qs('#category-name');
    const error = qs('#category-error');
    if (event.detail.successful) {
      if (input) {
        input.value = '';
        clearInvalid(input);
      }
      if (error) error.textContent = '';
      announce('Category added');
    }
  });

  document.addEventListener('htmx:responseError', (event) => {
    if (event.detail?.elt?.id !== 'category-form') return;
    const message = event.detail.xhr?.responseText || 'Could not save this category';
    const error = qs('#category-error');
    if (error) error.textContent = message;
    const input = qs('#category-name');
    if (input) describeInvalid(input, message);
  });

  document.addEventListener('htmx:afterRequest', (event) => {
    const button = event.detail?.elt;
    if (event.detail?.successful && button?.matches?.('.category-delete')) {
      announce('Category deleted');
    }
  });
}

initCategoryForm();
