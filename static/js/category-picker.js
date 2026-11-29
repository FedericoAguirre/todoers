// Category-add validation and focus management.
import { announce, describeInvalid, qs } from './dom.js';

export function initCategoryPicker() {
  document.addEventListener('htmx:validation:validate', (event) => {
    const input = event.target;
    if (input?.id !== 'category-name') return;
    if (input.value.trim().length === 0) {
      event.preventDefault();
      describeInvalid(input, 'Enter a category name');
    }
  });

  document.addEventListener('htmx:afterRequest', (event) => {
    const form = event.detail?.elt;
    if (form?.id !== 'category-form') return;
    const input = qs('#category-name');
    if (event.detail.successful && input) {
      input.value = '';
      announce('Category added');
    }
  });
}

initCategoryPicker();
