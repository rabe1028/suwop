Feature: Selected video lock destination
  Scenario: Cancel a lock change from the fixture gallery
    Given a gallery with a generated timeline video
    When I open the selected video
    And I open its edit menu
    And I request PIN verification
    And I authenticate with fixture credentials
    And I cancel the destination change
    And I close the lock sheet
    And I close the viewer
    Then the fixture reports zero writes and zero attempts
