// planner: build the server OCI image and publish it to registry.flavio.dev/planner.
//
// Jenkins job `planner` (Pipeline script from SCM, branch */main). The job only builds the image
// from the repository's Dockerfile and pushes it; it deploys nothing. A build publishes two tags:
// the release version (X.Y.Z, without the `v`) and `latest`.
//
// Each build must be a tagged release: the checked-out commit must carry a tag vX.Y.Z (or
// X.Y.Z), and that version must equal the workspace `version` in Cargo.toml, which the binaries
// report through `--version`. Otherwise the build fails before anything is built or pushed.
// Gitflow: tag the release on main, then build.
//
// The registry accepts unauthenticated pushes, so no credentials are used. Local images are
// removed after every build.

pipeline {
    agent { label 'amd64' }

    options {
        buildDiscarder(logRotator(numToKeepStr: '30'))
        disableConcurrentBuilds()
        timeout(time: 60, unit: 'MINUTES')
    }

    environment {
        IMAGE = 'registry.flavio.dev/planner'
    }

    stages {
        stage('Version') {
            steps {
                script {
                    env.COMMIT = sh(script: 'git rev-parse --short HEAD', returnStdout: true).trim()

                    // The Git plugin's checkout already fetches tags (`git fetch --tags`) unless
                    // the job disables it. Fetch them again so that a tag pushed after the
                    // checkout started, or a job configured without tags, is still seen. Best
                    // effort: outside the checkout step the SCM credentials are not bound, so
                    // the fetch may lack access; BatchMode keeps ssh from waiting on a prompt,
                    // and a missing tag is then reported by the check below.
                    sh '''
                        GIT_TERMINAL_PROMPT=0 GIT_SSH_COMMAND='ssh -o BatchMode=yes' \
                            git fetch --tags --force origin \
                            || echo "warning: git fetch --tags failed; using the tags of the checkout"
                    '''

                    env.VERSION = sh(returnStdout: true, script: '''
                        git tag --points-at HEAD \
                            | grep -E '^v?(0|[1-9][0-9]*)[.](0|[1-9][0-9]*)[.](0|[1-9][0-9]*)$' \
                            | sed 's/^v//' | sort -V | tail -n 1
                    ''').trim()
                    if (!env.VERSION) {
                        error("Commit ${env.COMMIT} has no release tag (vX.Y.Z): the image tag " +
                              "must be a release version. Tag the release on main before building.")
                    }

                    // The workspace version of Cargo.toml ([workspace.package] version), which
                    // every crate inherits.
                    env.CRATE_VERSION = sh(returnStdout: true, script: '''
                        awk -F'"' '
                            /^[[]/ { in_pkg = ($0 == "[workspace.package]") }
                            in_pkg && /^version[[:space:]]*=/ { print $2; exit }
                        ' Cargo.toml
                    ''').trim()
                    if (env.VERSION != env.CRATE_VERSION) {
                        error("Release tag version ${env.VERSION} of commit ${env.COMMIT} differs " +
                              "from the Cargo.toml workspace version '${env.CRATE_VERSION}'. " +
                              "Set [workspace.package] version to ${env.VERSION} before tagging.")
                    }

                    echo "Building ${env.IMAGE}:${env.VERSION} and ${env.IMAGE}:latest from ${env.COMMIT}"
                }
            }
        }

        stage('Build') {
            steps {
                sh '''
                    docker build --pull -t "$IMAGE:$VERSION" .
                    docker tag "$IMAGE:$VERSION" "$IMAGE:latest"
                '''
            }
        }

        stage('Push') {
            steps {
                sh '''
                    for tag in "$VERSION" latest; do
                        docker push "$IMAGE:$tag"
                    done
                '''
            }
        }
    }

    post {
        always {
            sh '''
                for tag in "${VERSION:-}" latest; do
                    [ -n "$tag" ] && docker image rm "$IMAGE:$tag" || true
                done
            '''
        }
    }
}
