/* Mirror a log line to the unified log, readable with
 *   log show --predicate 'subsystem == "com.kay-dutch.matrixdreams"'
 * The text is marked public so it is not redacted to <private>. */
#include <os/log.h>

static os_log_t matrix_dreams_log;

void matrix_dreams_os_log(const char *message) {
    if (matrix_dreams_log == NULL) {
        matrix_dreams_log = os_log_create("com.kay-dutch.matrixdreams", "saver");
    }
    os_log_with_type(matrix_dreams_log, OS_LOG_TYPE_DEFAULT, "%{public}s", message);
}
