# frozen_string_literal: true

# A strict projection of the part of CI that can affect release compilation.
# Read the YAML node tree as data, without resolving Ruby types or YAML aliases.
require 'json'
require 'psych'

class UnsupportedWorkflow < StandardError; end

def encode(node)
  raise UnsupportedWorkflow if node.respond_to?(:tag) && node.tag
  raise UnsupportedWorkflow if node.respond_to?(:anchor) && node.anchor

  case node
  when Psych::Nodes::Scalar
    ['scalar', node.style, node.value]
  when Psych::Nodes::Sequence
    ['sequence', node.children.map { |child| encode(child) }]
  when Psych::Nodes::Mapping
    ['mapping', mapping(node).transform_values { |value| encode(value) }]
  else
    raise UnsupportedWorkflow
  end
end

def mapping(node)
  raise UnsupportedWorkflow unless node.is_a?(Psych::Nodes::Mapping)

  node.children.each_slice(2).each_with_object({}) do |(key, value), fields|
    unless key.is_a?(Psych::Nodes::Scalar) && !key.anchor && !key.tag &&
           key.value != '<<' && !fields.key?(key.value)
      raise UnsupportedWorkflow
    end
    fields[key.value] = value
  end
end

def scalar(node)
  raise UnsupportedWorkflow unless node.is_a?(Psych::Nodes::Scalar)

  node.value
end

# A job-level `if` only decides whether the job runs. Elsewhere, an upstream output could reach the build.
def references_needs?(node)
  case node
  when Psych::Nodes::Scalar
    node.value.match?(/\bneeds\s*[.\[]/i)
  when Psych::Nodes::Sequence, Psych::Nodes::Mapping
    node.children.any? { |child| references_needs?(child) }
  else
    false
  end
end

def yaml_document(contents)
  docs = Psych.parse_stream(contents).children
  raise UnsupportedWorkflow unless docs.length == 1

  root = docs.first.root
  encode(root) # Reject aliases, explicit tags, merge keys and duplicate keys anywhere.
  root
end

def action_reference(step)
  fields = mapping(step).select { |key| key.casecmp?('uses') }
  raise UnsupportedWorkflow if fields.length > 1

  scalar(fields.values.first) unless fields.empty?
end

def verify_actions(steps, documents, visited)
  steps.map do |step|
    reference = action_reference(step)
    next unless reference

    if reference.match?(%r{\A\./\.github/actions/[A-Za-z0-9][A-Za-z0-9_.-]*\z})
      unless visited.key?(reference)
        visited[reference] = true
        local = reference.delete_prefix('./')
        manifests = %w[action.yml action.yaml].map { |file| documents["#{local}/#{file}"] }.compact
        raise UnsupportedWorkflow unless manifests.length == 1

        action = mapping(yaml_document(manifests.first))
        runs = mapping(action.fetch('runs'))
        children = runs.fetch('steps')
        unless scalar(runs.fetch('using')) == 'composite' && children.is_a?(Psych::Nodes::Sequence)
          raise UnsupportedWorkflow
        end
        verify_actions(children.children, documents, visited)
      end
    elsif !reference.match?(%r{\A[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_.-]+)+@[0-9a-f]{40}\z})
      raise UnsupportedWorkflow
    end
    encode(step)
  end.compact
end

def normalized_release_run(run)
  boundary = "  bash scripts/apple/build-rust-apple.sh --slices\n"
  prefix, location, suffix = run.partition(boundary)
  raise UnsupportedWorkflow if location.empty?

  # A new publishing shape must be reviewed before excluding it from the key.
  current = <<~'SHELL'
      printf 'package-args=--package\n' >> "$GITHUB_OUTPUT"
      # Later runs only restore verified slices from main pushes.
      if [[ "$GITHUB_EVENT_NAME" == push && "$GITHUB_REF" == refs/heads/main && -n "$key" ]]; then
        printf 'artifact-name=apple-release-slices-%s-%s-%s\n' \
          "$GITHUB_SHA" "$GITHUB_RUN_ATTEMPT" "$key" >> "$GITHUB_OUTPUT"
      fi
    fi
  SHELL
  prior = <<~'SHELL'
      printf 'package-args=--package\nartifact-name=apple-release-slices-%s-%s%s\n' \
        "$GITHUB_SHA" "$GITHUB_RUN_ATTEMPT" "${key:+-$key}" >> "$GITHUB_OUTPUT"
    fi
  SHELL
  receipt_gated = current.sub(
    ' && -n "$key" ]]; then',
    " && -n \"$key\" &&\n      -s Generated/RustSlices/build-inputs.json ]]; then"
  )
  raise UnsupportedWorkflow unless [receipt_gated, current, prior].include?(suffix)

  prefix + location
end

begin
  documents = JSON.parse(STDIN.read)
  workflow = mapping(yaml_document(documents.fetch('.github/workflows/ci.yml')))
  job = mapping(mapping(workflow.fetch('jobs')).fetch('apple-verify'))
  raise UnsupportedWorkflow if job.any? { |key, value| key != 'if' && references_needs?(value) }
  steps = job.fetch('steps')
  raise UnsupportedWorkflow unless steps.is_a?(Psych::Nodes::Sequence)

  release_index = steps.children.index do |step|
    (identity = mapping(step)['id']) && scalar(identity) == 'release-slices'
  end
  raise UnsupportedWorkflow unless release_index == 4

  publisher = steps.children[release_index + 1]
  publication = mapping(publisher)
  unless scalar(publication.fetch('name')) == 'Retain the revision-bound release slices' &&
         scalar(publication.fetch('uses')).match?(/\Aactions\/upload-artifact@[0-9a-f]{40}\z/)
    raise UnsupportedWorkflow
  end

  early_steps = steps.children.take(release_index).map { |step| mapping(step) }
  checkout, metrics, sdk, setup = early_steps
  unless scalar(checkout.fetch('uses')).match?(/\Aactions\/checkout@[0-9a-f]{40}\z/) &&
         scalar(metrics.fetch('uses')) == './.github/actions/ci-metrics' &&
         scalar(sdk.fetch('id')) == 'apple-sdk' &&
         scalar(setup.fetch('uses')) == './.github/actions/setup-ci'
    raise UnsupportedWorkflow
  end

  release = mapping(steps.children[release_index]).transform_values { |node| encode(node) }
  run_node = mapping(steps.children[release_index]).fetch('run')
  raise UnsupportedWorkflow unless run_node.style == Psych::Nodes::Scalar::LITERAL

  release.fetch('run')[-1] = normalized_release_run(scalar(run_node))
  # GitHub runs action pre-hooks at job start, including those declared later.
  # Hash all later declarations in full and validate the pinned local closure.
  visited = {}
  verify_actions(steps.children.take(release_index + 2), documents, visited)
  subsequent_actions = verify_actions(steps.children.drop(release_index + 2), documents, visited)
  puts JSON.generate(
    workflow: workflow.reject { |key| key == 'jobs' }.transform_values { |value| encode(value) },
    job: job.reject { |key| key == 'steps' }.transform_values { |value| encode(value) },
    preceding_steps: steps.children.take(release_index).map { |step| encode(step) },
    release: release,
    publication: encode(publisher),
    subsequent_actions: subsequent_actions
  )
rescue IndexError, JSON::ParserError, KeyError, Psych::Exception, UnsupportedWorkflow
  exit 1
end
