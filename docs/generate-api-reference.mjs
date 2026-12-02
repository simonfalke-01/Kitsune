import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

const [specPath, outputDirectory] = process.argv.slice(2);
if (!specPath || !outputDirectory) {
  throw new Error('Usage: node generate-api-reference.mjs <openapi.json> <chapter-directory>');
}

const spec = JSON.parse(await readFile(specPath, 'utf8'));
const methods = new Set(['get', 'put', 'post', 'delete', 'options', 'head', 'patch', 'trace']);
const schemaPrefix = '#/components/schemas/';
const schemas = spec.components.schemas;
const groups = new Map(
  spec.tags.map(({ name, description }) => [name, { description, operations: [] }])
);
const untagged = [];

for (const [path, item] of Object.entries(spec.paths)) {
  for (const [method, operation] of Object.entries(item)) {
    if (!methods.has(method)) {
      continue;
    }
    const parameters = new Map(
      (item.parameters ?? []).map((parameter) => [`${parameter.in}:${parameter.name}`, parameter])
    );
    for (const parameter of operation.parameters ?? []) {
      parameters.set(`${parameter.in}:${parameter.name}`, parameter);
    }
    const entry = {
      path,
      method: method.toUpperCase(),
      operation,
      parameters: [...parameters.values()]
    };
    const tag = (operation.tags ?? []).find((name) => groups.has(name));
    (groups.get(tag)?.operations ?? untagged).push(entry);
  }
}
if (untagged.length) {
  groups.set('other', { operations: untagged, description: '' });
}

function schemaAnchor(name) {
  return `schema-${name.toLowerCase()}`;
}

function schemaLink(name) {
  if (!Object.hasOwn(schemas, name)) {
    throw new Error(`Missing OpenAPI schema ${name}`);
  }
  return `[\`${name}\`](API_SCHEMAS.md#${schemaAnchor(name)})`;
}

function typeLabel(schema) {
  if (!schema) {
    return 'None';
  }
  if (schema.$ref?.startsWith(schemaPrefix)) {
    return schemaLink(schema.$ref.slice(schemaPrefix.length));
  }
  if (schema.type === 'array') {
    return `Array of ${typeLabel(schema.items)}`;
  }
  if (schema.enum) {
    return schema.enum.map((value) => `\`${JSON.stringify(value)}\``).join(', ');
  }
  if (schema.type) {
    const types = [schema.type]
      .flat()
      .map((type) => `\`${type}\``)
      .join(' or ');
    return schema.format ? `${types} (\`${schema.format}\`)` : types;
  }
  return 'See the OpenAPI schema';
}

function cell(text = '') {
  return text.replaceAll('|', '\\|').replaceAll(/\s*\r?\n\s*/g, ' ');
}

function contentRows(content) {
  const rows = Object.entries(content ?? {});
  return rows.length ? rows : [['', {}]];
}

function operationSection({ path, method, operation, parameters }) {
  const title = operation.operationId
    ? operation.operationId.replaceAll('_', ' ')
    : `${method} ${path}`;
  const lines = [`### ${title[0].toUpperCase()}${title.slice(1)}`, '', `\`${method} ${path}\``, ''];
  for (const description of new Set([operation.summary, operation.description])) {
    if (description) {
      lines.push(description, '');
    }
  }
  if (parameters.length) {
    lines.push(
      '| Parameter | Location | Required | Type | Description |',
      '| --- | --- | --- | --- | --- |'
    );
    for (const { name, in: location, required, schema, description } of parameters) {
      lines.push(
        `| \`${name}\` | ${location} | ${required ? 'Yes' : 'No'} | ${cell(typeLabel(schema))} | ${cell(description)} |`
      );
    }
    lines.push('');
  }
  const body = operation.requestBody;
  if (body) {
    for (const [mediaType, { schema }] of contentRows(body.content)) {
      lines.push(
        `**Request body** (${body.required ? 'required' : 'optional'}) is ${typeLabel(schema)} in \`${mediaType}\`.`,
        ''
      );
    }
  }
  lines.push('| Status | Media type | Response | Description |', '| --- | --- | --- | --- |');
  for (const [status, response] of Object.entries(operation.responses)) {
    for (const [mediaType, { schema }] of contentRows(response.content)) {
      lines.push(
        `| \`${status}\` | ${mediaType ? `\`${mediaType}\`` : 'None'} | ${cell(typeLabel(schema))} | ${cell(response.description)} |`
      );
    }
  }
  lines.push('');
  return lines.join('\n');
}

const endpointChapter = [
  '# API endpoints',
  '',
  `This reference covers the routes in Kitsune API ${spec.info.version}. Paths are relative to your competition's origin.`,
  '',
  '- [Interactive reference](/api/docs)',
  '- [OpenAPI JSON](/api/openapi.json)',
  '- [Authentication and examples](API.md)',
  ''
];
for (const [name, { description, operations }] of groups) {
  if (!operations.length) {
    continue;
  }
  endpointChapter.push(`## ${name[0].toUpperCase()}${name.slice(1)}`, '', description, '');
  for (const operation of operations) {
    endpointChapter.push(operationSection(operation));
  }
}

const schemaChapter = [
  '# API schemas',
  '',
  'These schemas define request bodies and response data. Required fields and tagged alternatives appear in the JSON Schema definitions.',
  '',
  '- [API endpoints](API_ENDPOINTS.md)',
  '- [Field and workflow examples](API_OPTIONS.md)',
  ''
];
for (const [name, schema] of Object.entries(schemas)) {
  schemaChapter.push(
    `<a id="${schemaAnchor(name)}"></a>`,
    '',
    `## ${name}`,
    '',
    schema.description ?? '',
    '',
    '\`\`\`json',
    JSON.stringify(schema, null, 2),
    '\`\`\`',
    ''
  );
}

await Promise.all([
  writeFile(join(outputDirectory, 'API_ENDPOINTS.md'), endpointChapter.join('\n') + '\n'),
  writeFile(join(outputDirectory, 'API_SCHEMAS.md'), schemaChapter.join('\n') + '\n')
]);
